//! Where the threads of Claude work in the world, as their `Activity` tells it: the state the
//! scene draws (`scene`), apart from it so that it is tested alone. Claude's spark turns toward
//! what it looks at; each agent at work has a builder, sent to the last place it worked at, that
//! goes home and fades once its thread ended.

use bevy::prelude::*;
use shared::claude::{Activity, ActivityKind, ThreadId, ThreadState, MAIN_THREAD};
use web_time::Instant;

use super::threads::{ClaudeThreads, Thread};

/// How long a builder takes to fly home and fade once its thread ended, in seconds.
pub const HOME_SECONDS: f32 = 1.5;
/// The fastest a builder flies, in blocks a second.
pub const FLIGHT_SPEED: f32 = 14.0;
/// How quickly a builder closes on where it goes: the part of the way left it flies in a
/// second is `1 - e^-FLIGHT_EASE`.
const FLIGHT_EASE: f32 = 2.5;

/// The work of the threads in the world.
#[derive(Resource, Default, Debug)]
pub struct Crew {
    /// Where Claude looks, while at work, after it asked for a picture.
    pub look: Option<Vec3>,
    /// A builder for each agent at work, and for those flying home.
    pub builders: Vec<Builder>,
}

/// The builder of an agent.
#[derive(Debug, Clone, PartialEq)]
pub struct Builder {
    pub thread: ThreadId,
    /// What its agent did last, and where.
    pub task: Option<Task>,
    /// The box of the last build of its agent: the site its beam and outline show.
    pub site: Option<(IVec3, IVec3)>,
    /// How long it has been going home, its thread ended; `None` at work.
    pub home_for: Option<f32>,
}

/// What an agent does at a place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Task {
    pub kind: ActivityKind,
    pub at: Vec3,
}

impl Builder {
    fn new(thread: ThreadId) -> Self {
        Self {
            thread,
            task: None,
            site: None,
            home_for: None,
        }
    }

    /// Whether its agent still works.
    pub fn at_work(&self) -> bool {
        self.home_for.is_none()
    }

    /// How much of it shows: all of it at work, less and less on its way home.
    pub fn shown(&self) -> f32 {
        self.home_for
            .map_or(1.0, |home| (1.0 - home / HOME_SECONDS).clamp(0.0, 1.0))
    }

    /// The site it works on, while it works.
    pub fn working_site(&self) -> Option<(IVec3, IVec3)> {
        self.site.filter(|_| self.at_work())
    }
}

impl Crew {
    /// Whether Claude's spark shows: once the player talked to Claude in this world, or an agent
    /// started.
    pub fn spark_shows(threads: &ClaudeThreads, now: Instant) -> bool {
        let claude = threads.get(MAIN_THREAD).and_then(|claude| claude.took(now));
        claude.is_some() || threads.iter().nth(1).is_some()
    }

    /// Follows the states of the threads: a builder for each agent that works, home for those
    /// that ended; Claude looks no more once it ended.
    pub fn follow(&mut self, threads: &ClaudeThreads) {
        if !threads.get(MAIN_THREAD).is_some_and(Thread::is_working) {
            self.look = None;
        }
        for agent in threads
            .iter()
            .filter(|thread| thread.head.id != MAIN_THREAD)
        {
            let known = self.builders.iter().any(|b| b.thread == agent.head.id);
            if agent.is_working() && !known {
                self.builders.push(Builder::new(agent.head.id));
            }
        }
        for builder in &mut self.builders {
            let working = threads.get(builder.thread).is_some_and(Thread::is_working);
            match (working, builder.home_for) {
                (true, Some(_)) => builder.home_for = None,
                (false, None) => {
                    builder.home_for = Some(0.0);
                    builder.task = None;
                    builder.site = None;
                }
                _ => {}
            }
        }
    }

    /// Takes what a thread does, its state being `state` (`None` for a thread never told of).
    /// Whether it lays blocks for an agent at work: a layer of a build.
    pub fn take(&mut self, activity: &Activity, state: Option<ThreadState>) -> bool {
        if state != Some(ThreadState::Working) || !activity.at.iter().all(|v| v.is_finite()) {
            return false;
        }
        let at = Vec3::from(activity.at);
        if activity.thread == MAIN_THREAD {
            if activity.kind == ActivityKind::Look {
                self.look = Some(at);
            }
            return false;
        }
        let index = match self
            .builders
            .iter()
            .position(|b| b.thread == activity.thread)
        {
            Some(index) => index,
            None => {
                self.builders.push(Builder::new(activity.thread));
                self.builders.len() - 1
            }
        };
        let builder = &mut self.builders[index];
        builder.home_for = None;
        builder.task = Some(Task {
            kind: activity.kind,
            at,
        });
        let laid = activity.kind == ActivityKind::Build;
        if laid {
            let block = at.floor().as_ivec3();
            let (lo, hi) = activity.area.map_or((block, block), |(a, b)| {
                let (a, b) = (IVec3::from(a), IVec3::from(b));
                (a.min(b), a.max(b))
            });
            builder.site = Some((lo, hi));
        }
        laid
    }

    /// Lets `seconds` go by: the builders on their way home fade, and go once faded.
    pub fn tick(&mut self, seconds: f32) {
        for builder in &mut self.builders {
            if let Some(home) = builder.home_for.as_mut() {
                *home += seconds;
            }
        }
        self.builders
            .retain(|builder| builder.home_for.is_none_or(|home| home < HOME_SECONDS));
    }

    pub fn builder(&self, thread: ThreadId) -> Option<&Builder> {
        self.builders
            .iter()
            .find(|builder| builder.thread == thread)
    }
}

/// Where something flying from `from` toward `to` is `seconds` later: it eases in, and never
/// goes faster than `FLIGHT_SPEED`.
pub fn fly(from: Vec3, to: Vec3, seconds: f32) -> Vec3 {
    let eased = (to - from) * (1.0 - (-FLIGHT_EASE * seconds).exp());
    from + eased.clamp_length_max(FLIGHT_SPEED * seconds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::claude::{ClaudeNews, ThreadHead};

    fn head(id: ThreadId, state: ThreadState) -> ClaudeNews {
        ClaudeNews::Thread(ThreadHead {
            id,
            title: format!("thread {id}"),
            state,
        })
    }

    fn activity(thread: ThreadId, kind: ActivityKind, at: [f32; 3]) -> Activity {
        Activity {
            thread,
            kind,
            at,
            area: None,
        }
    }

    /// The crew told of `activity`, as the scene tells it.
    fn take(crew: &mut Crew, threads: &ClaudeThreads, activity: &Activity) -> bool {
        let state = threads.get(activity.thread).map(|thread| thread.head.state);
        crew.take(activity, state)
    }

    #[test]
    fn an_agent_at_work_has_a_builder_sent_where_it_works() {
        let (mut threads, mut crew) = (ClaudeThreads::default(), Crew::default());
        threads.receive(head(1, ThreadState::Working), Instant::now());
        crew.follow(&threads);
        let builder = crew.builder(1).expect("a builder as soon as it works");
        assert!(builder.at_work() && builder.task.is_none());

        let read = activity(1, ActivityKind::Read, [3.0, 64.0, 5.0]);
        assert!(!take(&mut crew, &threads, &read), "a read lays nothing");
        let task = crew.builder(1).unwrap().task.unwrap();
        assert_eq!(task.at, Vec3::from(read.at));

        let mut layer = activity(1, ActivityKind::Build, [4.5, 66.5, 6.5]);
        layer.area = Some(([8, 70, 9], [2, 65, 3]));
        assert!(take(&mut crew, &threads, &layer), "a layer is laid");
        let builder = crew.builder(1).unwrap();
        assert_eq!(builder.task.unwrap().kind, ActivityKind::Build);
        let (lo, hi) = builder.working_site().expect("its site shows");
        assert!(lo.cmple(hi).all(), "the corners of the site come in order");

        // a look afterwards moves it, and its site stays shown
        let look = activity(1, ActivityKind::Look, [-10.0, 70.0, 0.0]);
        take(&mut crew, &threads, &look);
        let builder = crew.builder(1).unwrap();
        assert_eq!(builder.task.unwrap().at, Vec3::from(look.at));
        assert!(builder.working_site().is_some());
    }

    #[test]
    fn a_builder_goes_home_once_its_thread_ended_then_goes() {
        for end in [ThreadState::Done, ThreadState::Failed, ThreadState::Stopped] {
            let (mut threads, mut crew) = (ClaudeThreads::default(), Crew::default());
            threads.receive(head(1, ThreadState::Working), Instant::now());
            crew.follow(&threads);
            let mut layer = activity(1, ActivityKind::Build, [0.5, 64.5, 0.5]);
            layer.area = Some(([0, 64, 0], [4, 68, 4]));
            take(&mut crew, &threads, &layer);

            threads.receive(head(1, end), Instant::now());
            crew.follow(&threads);
            let builder = crew.builder(1).expect("it flies home first");
            assert!(!builder.at_work() && builder.task.is_none());
            assert!(builder.working_site().is_none(), "its site shows no more");
            let mut before = builder.shown();
            let step = HOME_SECONDS / 8.0;
            while let Some(builder) = crew.builder(1) {
                assert!(builder.shown() <= before, "it fades on its way");
                before = builder.shown();
                crew.tick(step);
            }
            assert!(before < 1.0);
        }
    }

    #[test]
    fn a_builder_sent_home_works_again_when_its_thread_does() {
        let (mut threads, mut crew) = (ClaudeThreads::default(), Crew::default());
        threads.receive(head(1, ThreadState::Working), Instant::now());
        crew.follow(&threads);
        threads.receive(head(1, ThreadState::Done), Instant::now());
        crew.follow(&threads);
        crew.tick(HOME_SECONDS / 4.0);
        threads.receive(head(1, ThreadState::Working), Instant::now());
        crew.follow(&threads);
        let builder = crew.builder(1).unwrap();
        assert!(builder.at_work());
        assert_eq!(builder.shown(), 1.0);
        assert_eq!(crew.builders.len(), 1, "one builder a thread");
    }

    #[test]
    fn the_work_of_a_thread_unknown_or_ended_is_ignored() {
        let (mut threads, mut crew) = (ClaudeThreads::default(), Crew::default());
        let unknown = activity(7, ActivityKind::Build, [0.0, 64.0, 0.0]);
        assert!(!take(&mut crew, &threads, &unknown));
        threads.receive(head(2, ThreadState::Working), Instant::now());
        threads.receive(head(2, ThreadState::Done), Instant::now());
        crew.follow(&threads);
        crew.tick(HOME_SECONDS);
        let ended = activity(2, ActivityKind::Build, [0.0, 64.0, 0.0]);
        assert!(!take(&mut crew, &threads, &ended));
        threads.receive(head(3, ThreadState::Working), Instant::now());
        let nowhere = activity(3, ActivityKind::Look, [f32::NAN, 64.0, 0.0]);
        assert!(!take(&mut crew, &threads, &nowhere));
        assert!(crew.builders.is_empty(), "{crew:?}");
    }

    #[test]
    fn claude_turns_to_what_it_looks_at_while_it_works() {
        let (mut threads, mut crew) = (ClaudeThreads::default(), Crew::default());
        let now = Instant::now();
        assert!(
            !Crew::spark_shows(&threads, now),
            "no spark before any talk"
        );
        let look = activity(MAIN_THREAD, ActivityKind::Look, [1.0, 70.0, 1.0]);
        assert!(!take(&mut crew, &threads, &look), "idle, it looks nowhere");
        assert_eq!(crew.look, None);

        threads.receive(head(MAIN_THREAD, ThreadState::Working), now);
        assert!(Crew::spark_shows(&threads, now));
        crew.follow(&threads);
        take(&mut crew, &threads, &look);
        assert_eq!(crew.look, Some(Vec3::from(look.at)));
        assert!(crew.builders.is_empty(), "Claude has no builder");

        threads.receive(head(MAIN_THREAD, ThreadState::Done), now);
        crew.follow(&threads);
        assert_eq!(crew.look, None);
        assert!(Crew::spark_shows(&threads, now), "the spark stays");
    }

    #[test]
    fn a_flight_eases_in_and_keeps_under_its_speed() {
        let (from, to) = (Vec3::ZERO, Vec3::new(200.0, 30.0, -80.0));
        let step = 1.0 / 60.0;
        let mut at = from;
        let mut left = at.distance(to);
        for _ in 0..60 * 60 {
            let next = fly(at, to, step);
            assert!(next.distance(at) <= FLIGHT_SPEED * step + 1e-4);
            assert!(next.distance(to) <= left);
            left = next.distance(to);
            at = next;
        }
        assert!(left < 0.01, "it arrives: {left}");
        // near, it eases in rather than overshoots
        let near = fly(to - Vec3::X * 0.1, to, step);
        assert!(near.x < to.x);
    }
}
