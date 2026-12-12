//! The threads of this game, as the server told them.

use bevy::prelude::*;
use shared::claude::{ClaudeNews, ThreadHead, ThreadId, ThreadLine, ThreadState, MAIN_THREAD};
use web_time::{Duration, Instant};

use crate::i18n::{tr, tr_lang, trf};
use crate::ui::theme;

/// The most lines a thread keeps; the oldest go first.
pub const MAX_LINES: usize = 400;

/// What the drawer shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    /// The threads, as cards.
    List,
    Thread(ThreadId),
}

/// The threads of this game: that of Claude, which is always there, and its agents.
#[derive(Resource)]
pub struct ClaudeThreads {
    threads: Vec<Thread>,
    /// What the drawer is asked to show, opening if it is closed.
    pub show: Option<View>,
    /// What gets the focus back once the drawer that opens for `show` closes, if anything.
    pub opener: Option<Entity>,
}

impl Default for ClaudeThreads {
    fn default() -> Self {
        Self {
            threads: vec![Thread::new(ThreadHead {
                id: MAIN_THREAD,
                title: tr("claude.name").to_string(),
                state: ThreadState::Done,
            })],
            show: None,
            opener: None,
        }
    }
}

/// A thread: what it is, and what it wrote and did.
pub struct Thread {
    pub head: ThreadHead,
    lines: Vec<ThreadLine>,
    /// The lines dropped from the front, past `MAX_LINES`: the number of the first kept.
    dropped: usize,
    /// When its last work began.
    began: Option<Instant>,
    /// When its last work ended, unless it is under way.
    ended: Option<Instant>,
}

impl Thread {
    fn new(head: ThreadHead) -> Self {
        Self {
            head,
            lines: Vec::new(),
            dropped: 0,
            began: None,
            ended: None,
        }
    }

    /// Takes its state at `now`: work that begins, goes on or ends.
    fn turn(&mut self, head: ThreadHead, now: Instant) {
        let working = head.state == ThreadState::Working;
        let was_working = self.is_working() && self.began.is_some();
        if working && !was_working {
            self.began = Some(now);
            self.ended = None;
        } else if !working && was_working {
            self.ended = Some(now);
        }
        self.head = head;
    }

    pub fn is_working(&self) -> bool {
        self.head.state == ThreadState::Working
    }

    /// The lines from the number `from` of those ever told, and the number after the last.
    pub fn lines_from(&self, from: usize) -> (&[ThreadLine], usize) {
        let kept = from.saturating_sub(self.dropped).min(self.lines.len());
        (&self.lines[kept..], self.dropped + self.lines.len())
    }

    /// How long its last work took, or has taken so far.
    pub fn took(&self, now: Instant) -> Option<Duration> {
        let began = self.began?;
        Some(self.ended.unwrap_or(now).saturating_duration_since(began))
    }

    /// How long ago its last work ended; `None` at work, or before any.
    pub fn ended_for(&self, now: Instant) -> Option<Duration> {
        Some(now.saturating_duration_since(self.ended?))
    }

    /// What it does now: the tool it called and is waiting for, else the text it wrote last,
    /// else that it thinks. In `chars` characters.
    pub fn doing(&self, chars: usize) -> String {
        let doing = match self.lines.last() {
            Some(ThreadLine::Called { tool, detail }) => super::tools::summary(tool, detail),
            Some(ThreadLine::Said(text)) => text.clone(),
            _ => tr("claude.thinking").to_string(),
        };
        short(&doing, chars)
    }

    /// The line under its title: what it does, else how it ended.
    pub fn summary(&self, chars: usize) -> String {
        let last_words = || {
            self.lines.iter().rev().find_map(|line| match line {
                ThreadLine::Said(text) => Some(text.as_str()),
                _ => None,
            })
        };
        match self.head.state {
            ThreadState::Working => self.doing(chars),
            ThreadState::Done => short(last_words().unwrap_or(tr("claude.ready")), chars),
            ThreadState::Failed => short(&self.why_failed(), chars),
            ThreadState::Stopped => short(tr("claude.state.stopped"), chars),
        }
    }

    /// Why it could not go on: its last failure, else the last refusal of a tool, else that it
    /// failed.
    pub fn why_failed(&self) -> String {
        self.lines
            .iter()
            .rev()
            .find_map(|line| match line {
                ThreadLine::Failed(why) => Some(tr_lang(why)),
                ThreadLine::Answered { ok: false, detail } => Some(super::tools::readable(detail)),
                _ => None,
            })
            .filter(|why| !why.is_empty())
            .unwrap_or_else(|| tr("claude.state.failed").to_string())
    }

    /// Its state in words, with the time its work took.
    pub fn status(&self, now: Instant) -> String {
        let key = match self.head.state {
            ThreadState::Working => "claude.state.working_for",
            ThreadState::Done if self.began.is_none() => return tr("claude.ready").to_string(),
            ThreadState::Done => "claude.state.done_in",
            ThreadState::Failed => return tr("claude.state.failed").to_string(),
            ThreadState::Stopped => return tr("claude.state.stopped").to_string(),
        };
        let time = self.took(now).map(time_text).unwrap_or_default();
        trf(key, &[("time", &time)])
    }

    /// The colour of its dot at `now`: beating while it works.
    pub fn colour(&self, now: Instant) -> Color {
        match self.head.state {
            ThreadState::Working => {
                let beat = self.took(now).unwrap_or_default().as_secs_f32() * 5.0;
                theme::accent().with_alpha(0.55 + 0.45 * beat.sin())
            }
            // never asked anything
            ThreadState::Done if self.began.is_none() => theme::muted(),
            state => colour_of(state),
        }
    }
}

/// The colour of a state.
pub fn colour_of(state: ThreadState) -> Color {
    match state {
        ThreadState::Working => theme::accent(),
        ThreadState::Done => theme::ok(),
        ThreadState::Failed => theme::danger(),
        ThreadState::Stopped => theme::muted(),
    }
}

/// A time of work in words: `12 s`, `3 min 4 s`.
pub fn time_text(time: Duration) -> String {
    let seconds = time.as_secs();
    let (minutes, rest) = (seconds / 60, seconds % 60);
    if minutes == 0 {
        trf("claude.time.seconds", &[("seconds", &rest)])
    } else {
        trf(
            "claude.time.minutes",
            &[("minutes", &minutes), ("seconds", &rest)],
        )
    }
}

/// `text` on one line, cut at `chars` characters.
pub fn short(text: &str, chars: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(chars) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line,
    }
}

impl ClaudeThreads {
    /// Takes the news of the server, at `now`.
    pub fn receive(&mut self, news: ClaudeNews, now: Instant) {
        match news {
            ClaudeNews::Thread(head) => {
                let known = self.threads.iter().position(|t| t.head.id == head.id);
                let index = known.unwrap_or_else(|| {
                    let state = ThreadState::Done;
                    self.threads.push(Thread::new(ThreadHead {
                        state,
                        ..head.clone()
                    }));
                    self.threads.len() - 1
                });
                self.threads[index].turn(head, now);
            }
            ClaudeNews::Line { thread, line } => {
                let Some(thread) = self.threads.iter_mut().find(|t| t.head.id == thread) else {
                    return;
                };
                thread.lines.push(line);
                let over = thread.lines.len().saturating_sub(MAX_LINES);
                thread.lines.drain(..over);
                thread.dropped += over;
            }
            ClaudeNews::Show => self.show = Some(View::List),
            // drawn by `super::picture`, shown by `super::scene`
            ClaudeNews::Look { .. } | ClaudeNews::Activity(_) => {}
        }
    }

    pub fn get(&self, id: ThreadId) -> Option<&Thread> {
        self.threads.iter().find(|thread| thread.head.id == id)
    }

    /// The threads in the order they started, that of Claude first.
    pub fn iter(&self) -> impl Iterator<Item = &Thread> {
        self.threads.iter()
    }

    /// The threads as the list shows them: that of Claude, then the agents at work, then those
    /// that ended, the last to end first.
    pub fn ordered(&self) -> Vec<ThreadId> {
        let mut agents: Vec<&Thread> = self.threads.iter().skip(1).collect();
        agents.sort_by_key(|agent| (!agent.is_working(), std::cmp::Reverse(agent.ended)));
        std::iter::once(MAIN_THREAD)
            .chain(agents.iter().map(|agent| agent.head.id))
            .collect()
    }

    /// How many agents are at work.
    pub fn agents_at_work(&self) -> usize {
        let agents = self.threads.iter().skip(1);
        agents.filter(|agent| agent.is_working()).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(id: ThreadId, state: ThreadState) -> ClaudeNews {
        ClaudeNews::Thread(ThreadHead {
            id,
            title: format!("thread {id}"),
            state,
        })
    }

    fn line(thread: ThreadId, line: ThreadLine) -> ClaudeNews {
        ClaudeNews::Line { thread, line }
    }

    #[test]
    fn the_time_of_a_thread_runs_while_it_works_and_stands_once_it_ended() {
        let mut threads = ClaudeThreads::default();
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        assert_eq!(threads.get(MAIN_THREAD).unwrap().took(start), None);

        threads.receive(head(1, ThreadState::Working), at(0));
        // told again at work, its time goes on
        threads.receive(head(1, ThreadState::Working), at(4));
        let agent = threads.get(1).unwrap();
        assert!(agent.is_working());
        assert_eq!(agent.took(at(10)), Some(Duration::from_secs(10)));
        assert_eq!(agent.ended_for(at(10)), None);

        threads.receive(head(1, ThreadState::Stopped), at(12));
        let agent = threads.get(1).unwrap();
        assert_eq!(agent.took(at(60)), Some(Duration::from_secs(12)));
        assert_eq!(agent.ended_for(at(60)), Some(Duration::from_secs(48)));

        // written to again, it starts anew
        threads.receive(head(1, ThreadState::Working), at(100));
        let agent = threads.get(1).unwrap();
        assert_eq!(agent.took(at(101)), Some(Duration::from_secs(1)));
        assert_eq!(agent.ended_for(at(101)), None);
    }

    #[test]
    fn the_list_has_claude_then_the_agents_at_work_then_the_last_to_end() {
        let mut threads = ClaudeThreads::default();
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        for id in 1..=4 {
            threads.receive(head(id, ThreadState::Working), at(id as u64));
        }
        assert_eq!(threads.agents_at_work(), 4);
        threads.receive(head(1, ThreadState::Done), at(10));
        threads.receive(head(3, ThreadState::Failed), at(20));
        assert_eq!(threads.ordered(), [MAIN_THREAD, 2, 4, 3, 1]);
        assert_eq!(threads.agents_at_work(), 2);
    }

    #[test]
    fn a_thread_tells_the_tool_waited_for_else_its_last_words_else_that_it_thinks() {
        let mut threads = ClaudeThreads::default();
        let now = Instant::now();
        threads.receive(head(1, ThreadState::Working), now);
        threads.receive(line(1, ThreadLine::Asked("a house".into())), now);
        let doing = |threads: &ClaudeThreads| threads.get(1).unwrap().doing(30);
        assert_eq!(doing(&threads), tr("claude.thinking"));
        let called = ThreadLine::Called {
            tool: "command".into(),
            detail: "/fill 0 0 0 1 1 1 stone".into(),
        };
        threads.receive(line(1, called), now);
        assert!(doing(&threads).contains("/fill"));
        let answered = ThreadLine::Answered {
            ok: true,
            detail: String::new(),
        };
        threads.receive(line(1, answered), now);
        assert_eq!(doing(&threads), tr("claude.thinking"));
        threads.receive(line(1, ThreadLine::Said("words\n\n".repeat(30))), now);
        let words = doing(&threads);
        assert!(words.chars().count() <= 31 && !words.contains('\n'));

        // ended, its last words are its report
        threads.receive(line(1, ThreadLine::Said("The house stands.".into())), now);
        threads.receive(line(1, ThreadLine::Ended { ms: 5, turns: 1 }), now);
        threads.receive(head(1, ThreadState::Done), now);
        assert_eq!(threads.get(1).unwrap().summary(30), "The house stands.");
    }

    #[test]
    fn a_thread_keeps_its_last_lines_and_gives_those_not_shown_yet() {
        let mut threads = ClaudeThreads::default();
        let now = Instant::now();
        let said = |index: usize| ThreadLine::Said(index.to_string());
        for index in 0..MAX_LINES + 5 {
            threads.receive(line(MAIN_THREAD, said(index)), now);
        }
        let claude = threads.get(MAIN_THREAD).unwrap();
        let (all, end) = claude.lines_from(0);
        assert_eq!((all.len(), end), (MAX_LINES, MAX_LINES + 5));
        assert_eq!(all[0], said(5), "the oldest went");
        let (new, _) = claude.lines_from(end - 2);
        assert_eq!(new, [said(MAX_LINES + 3), said(MAX_LINES + 4)]);
        assert!(claude.lines_from(end).0.is_empty());
        // a line of a thread never told of is not kept
        threads.receive(line(9, said(0)), now);
        assert!(threads.get(9).is_none());
    }
}
