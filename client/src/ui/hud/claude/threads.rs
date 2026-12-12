//! The threads of this game, as the server told them.

use bevy::prelude::*;
use shared::claude::{
    Activity, ActivityKind, ClaudeNews, PlanStep, StepState, ThreadHead, ThreadId, ThreadLine,
    ThreadState, MAIN_THREAD,
};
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
    /// Whether the drawer that shows `show` gives the focus to its field, to write at once.
    pub write: bool,
    /// Claude's plan, as it wrote it last.
    plan: Vec<PlanEntry>,
}

/// A step of Claude's plan, with when it began and ended as far as the game saw.
#[derive(Clone, Debug)]
pub struct PlanEntry {
    pub step: PlanStep,
    began: Option<Instant>,
    ended: Option<Instant>,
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
            write: false,
            plan: Vec::new(),
        }
    }
}

/// A thread: what it is, and what it wrote and did.
pub struct Thread {
    pub head: ThreadHead,
    lines: Vec<ThreadLine>,
    /// The lines dropped from the front, past `MAX_LINES`: the number of the first kept.
    dropped: usize,
    /// How many of those were calls of `look`.
    looks_dropped: usize,
    /// When its last work began.
    began: Option<Instant>,
    /// When its last work ended, unless it is under way.
    ended: Option<Instant>,
    /// How far the build it lays has risen: its box, and the part of its layers laid.
    progress: Option<(([i32; 3], [i32; 3]), f32)>,
    /// Where it worked last: the middle of the box it worked on, else the point.
    site: Option<Vec3>,
}

impl Thread {
    fn new(head: ThreadHead) -> Self {
        Self {
            head,
            lines: Vec::new(),
            dropped: 0,
            looks_dropped: 0,
            began: None,
            ended: None,
            progress: None,
            site: None,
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
        if !working {
            self.progress = None;
        }
        self.head = head;
    }

    pub fn is_working(&self) -> bool {
        self.head.state == ThreadState::Working
    }

    /// Where it worked last, if the game was told.
    pub fn site(&self) -> Option<Vec3> {
        self.site
    }

    /// How far its work has gone, 0 to 1, when the game knows it: the layers laid of the build
    /// under way. None rather than a guess.
    pub fn progress(&self) -> Option<f32> {
        self.progress.map(|(_, part)| part)
    }

    /// Takes what it does in the world: a layer of a build tells how far the build rose.
    fn act(&mut self, activity: &Activity) {
        self.site = Some(match activity.area {
            Some((low, high)) => {
                (IVec3::from(low).as_vec3() + IVec3::from(high).as_vec3()) / 2.0 + Vec3::splat(0.5)
            }
            None => Vec3::from(activity.at),
        });
        let Some(area @ (low, high)) = activity.area else {
            return;
        };
        if activity.kind != ActivityKind::Build || !self.is_working() {
            return;
        }
        let (bottom, top) = (low[1].min(high[1]), low[1].max(high[1]));
        let layer = activity.at[1].floor() as i32;
        let part = (layer - bottom + 1) as f32 / (top - bottom + 1) as f32;
        let part = part.clamp(0.0, 1.0);
        // the layers of one build only rise
        let before = self
            .progress
            .filter(|(was, _)| *was == area)
            .map_or(0.0, |p| p.1);
        self.progress = Some((area, part.max(before)));
    }

    /// The lines from the number `from` of those ever told, and the number after the last.
    pub fn lines_from(&self, from: usize) -> (&[ThreadLine], usize) {
        let kept = from.saturating_sub(self.dropped).min(self.lines.len());
        (&self.lines[kept..], self.dropped + self.lines.len())
    }

    /// The number of the call of `look` at the line `number` of those ever told, from 0: what its
    /// picture is kept as (`super::picture::Gallery`).
    pub fn look_number(&self, number: usize) -> usize {
        let kept = number.saturating_sub(self.dropped).min(self.lines.len());
        let looks = self.lines[..kept]
            .iter()
            .filter(|line| is_look(line))
            .count();
        self.looks_dropped + looks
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

/// Whether `line` is a call of `look`, which takes a picture.
pub fn is_look(line: &ThreadLine) -> bool {
    matches!(line, ThreadLine::Called { tool, .. } if tool == LOOK)
}

/// The tool that takes a picture.
pub const LOOK: &str = "look";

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
                if matches!(line, ThreadLine::Answered { .. }) {
                    // the build under way, if any, is over
                    thread.progress = None;
                }
                thread.lines.push(line);
                let over = thread.lines.len().saturating_sub(MAX_LINES);
                let looks = thread.lines[..over].iter().filter(|line| is_look(line));
                thread.looks_dropped += looks.count();
                thread.lines.drain(..over);
                thread.dropped += over;
            }
            ClaudeNews::Show => self.show = Some(View::List),
            ClaudeNews::Activity(activity) => {
                if let Some(thread) = self
                    .threads
                    .iter_mut()
                    .find(|t| t.head.id == activity.thread)
                {
                    thread.act(&activity);
                }
            }
            ClaudeNews::Plan { steps } => self.replan(steps, now),
            // drawn by `super::picture`
            ClaudeNews::Look { .. } => {}
            // played by `super::pilot`
            ClaudeNews::Piloting(_) | ClaudeNews::Pilot(_) => {}
        }
        self.time_steps(now);
    }

    /// Takes the plan `steps`: a step kept from the plan before, by its text, keeps its times.
    fn replan(&mut self, steps: Vec<PlanStep>, now: Instant) {
        let before = std::mem::take(&mut self.plan);
        self.plan = steps
            .into_iter()
            .map(|step| {
                let kept = before.iter().find(|entry| entry.step.text == step.text);
                PlanEntry {
                    began: kept.and_then(|entry| entry.began),
                    ended: kept.and_then(|entry| entry.ended),
                    step,
                }
            })
            .collect();
        self.time_steps(now);
    }

    /// Notes when the steps that no agent does began and ended, as Claude told their states.
    fn time_steps(&mut self, now: Instant) {
        for entry in self
            .plan
            .iter_mut()
            .filter(|entry| entry.step.agent.is_none())
        {
            match entry.step.state {
                Some(StepState::Doing) => {
                    entry.began.get_or_insert(now);
                    entry.ended = None;
                }
                Some(StepState::Done | StepState::Failed) => {
                    entry.ended.get_or_insert(now);
                }
                Some(StepState::Todo) | None => {
                    entry.began = None;
                    entry.ended = None;
                }
            }
        }
    }

    /// Claude's plan, in its order.
    pub fn plan(&self) -> &[PlanEntry] {
        &self.plan
    }

    /// Where the step `entry` is: as Claude told it, else as its agent is, else to do. An agent
    /// stopped leaves its step failed.
    pub fn step_state(&self, entry: &PlanEntry) -> StepState {
        if let Some(state) = entry.step.state {
            return state;
        }
        let Some(agent) = entry.step.agent.and_then(|id| self.get(id)) else {
            return StepState::Todo;
        };
        match agent.head.state {
            ThreadState::Working => StepState::Doing,
            ThreadState::Done if agent.began.is_none() => StepState::Todo,
            ThreadState::Done => StepState::Done,
            ThreadState::Failed | ThreadState::Stopped => StepState::Failed,
        }
    }

    /// How long the step `entry` took, or has taken so far: the time of its agent, else what the
    /// game saw of it.
    pub fn step_time(&self, entry: &PlanEntry, now: Instant) -> Option<Duration> {
        if let Some(agent) = entry.step.agent.and_then(|id| self.get(id)) {
            return agent.took(now);
        }
        let began = entry.began?;
        Some(entry.ended.unwrap_or(now).saturating_duration_since(began))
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

    fn layer(thread: ThreadId, y: f32, area: ([i32; 3], [i32; 3])) -> ClaudeNews {
        ClaudeNews::Activity(Activity {
            thread,
            kind: ActivityKind::Build,
            at: [0.5, y, 0.5],
            area: Some(area),
        })
    }

    #[test]
    fn a_build_rises_layer_by_layer_and_its_progress_goes_once_it_is_answered() {
        let mut threads = ClaudeThreads::default();
        let now = Instant::now();
        threads.receive(head(1, ThreadState::Working), now);
        let progress = |threads: &ClaudeThreads| threads.get(1).unwrap().progress();
        assert_eq!(progress(&threads), None, "nothing known, no bar");
        // a read tells no progress
        let read = ClaudeNews::Activity(Activity {
            thread: 1,
            kind: ActivityKind::Read,
            at: [0.0; 3],
            area: Some(([0, 0, 0], [4, 4, 4])),
        });
        threads.receive(read, now);
        assert_eq!(progress(&threads), None);

        let area = ([0, 10, 0], [4, 19, 4]);
        threads.receive(layer(1, 10.5, area), now);
        let low = progress(&threads).unwrap();
        threads.receive(layer(1, 15.5, area), now);
        let high = progress(&threads).unwrap();
        assert!(0.0 < low && low < high && high < 1.0, "{low} {high}");
        // a layer told late does not take it back down
        threads.receive(layer(1, 12.5, area), now);
        assert_eq!(progress(&threads), Some(high));
        threads.receive(layer(1, 19.5, area), now);
        assert_eq!(progress(&threads), Some(1.0));

        let answered = ThreadLine::Answered {
            ok: true,
            detail: String::new(),
        };
        threads.receive(line(1, answered), now);
        assert_eq!(progress(&threads), None);
        // nor once the thread ended
        threads.receive(layer(1, 12.5, area), now);
        threads.receive(head(1, ThreadState::Done), now);
        assert_eq!(progress(&threads), None);
    }

    #[test]
    fn a_step_of_the_plan_follows_its_agent_unless_claude_tells_its_state() {
        let mut threads = ClaudeThreads::default();
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let step = |text: &str, agent, state| PlanStep {
            text: text.into(),
            agent,
            state,
        };
        threads.receive(head(1, ThreadState::Working), at(0));
        let plan = ClaudeNews::Plan {
            steps: vec![
                step("tower", Some(1), None),
                step("garden", None, Some(StepState::Doing)),
                step("path", None, None),
            ],
        };
        threads.receive(plan, at(2));
        let states = |threads: &ClaudeThreads| -> Vec<StepState> {
            let plan = threads.plan();
            plan.iter().map(|entry| threads.step_state(entry)).collect()
        };
        use StepState::*;
        assert_eq!(states(&threads), [Doing, Doing, Todo]);
        threads.receive(head(1, ThreadState::Failed), at(5));
        assert_eq!(states(&threads), [Failed, Doing, Todo]);
        let times = |threads: &ClaudeThreads, now| -> Vec<Option<Duration>> {
            let plan = threads.plan();
            plan.iter()
                .map(|entry| threads.step_time(entry, now))
                .collect()
        };
        let seconds = Duration::from_secs;
        assert_eq!(
            times(&threads, at(10)),
            [Some(seconds(5)), Some(seconds(8)), None]
        );

        // written again, a step keeps its time, and one done stands still
        let plan = ClaudeNews::Plan {
            steps: vec![
                step("tower", Some(1), None),
                step("garden", None, Some(StepState::Done)),
                step("path", None, Some(StepState::Doing)),
            ],
        };
        threads.receive(plan, at(12));
        assert_eq!(states(&threads), [Failed, Done, Doing]);
        let later = times(&threads, at(20));
        assert_eq!(later[1], Some(seconds(10)));
        assert_eq!(later[2], Some(seconds(8)));
    }

    #[test]
    fn a_call_of_look_keeps_its_number_as_the_oldest_lines_go() {
        let mut threads = ClaudeThreads::default();
        let now = Instant::now();
        let look = || {
            line(
                MAIN_THREAD,
                ThreadLine::Called {
                    tool: LOOK.into(),
                    detail: String::new(),
                },
            )
        };
        threads.receive(look(), now);
        threads.receive(line(MAIN_THREAD, ThreadLine::Said("a".into())), now);
        threads.receive(look(), now);
        let claude = threads.get(MAIN_THREAD).unwrap();
        assert_eq!((claude.look_number(0), claude.look_number(2)), (0, 1));
        for _ in 0..MAX_LINES {
            threads.receive(line(MAIN_THREAD, ThreadLine::Said("b".into())), now);
        }
        threads.receive(look(), now);
        let claude = threads.get(MAIN_THREAD).unwrap();
        let (_, end) = claude.lines_from(0);
        assert_eq!(
            claude.look_number(end - 1),
            2,
            "counted with the looks dropped"
        );
    }
}
