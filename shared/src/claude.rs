//! The threads of `/claude` (`docs/rfcs/agent-bridge.md`): the conversation of the player of a
//! solo world with Claude, and the agents Claude starts to do the work. What the server tells
//! their player of them, line by line as Claude Code writes it, and what the player orders back.
//! Feature messages (`FeatureCodec`): the core enums stay as they are.

use serde::{Deserialize, Serialize};

use crate::features::FeatureCodec;
use crate::messages::LangText;

/// The id of the feature of the threads.
pub const CLAUDE_FEATURE: &str = "rustcraft:claude";

/// A thread of the world: `MAIN_THREAD`, then its agents, numbered as they start.
pub type ThreadId = u32;

/// The thread of the conversation of the player with Claude, who directs the agents.
pub const MAIN_THREAD: ThreadId = 0;

/// The longest message a thread takes from its player, in characters.
pub const MESSAGE_CHARS: usize = 1000;

/// The most bytes of a picture an agent asked for.
pub const PICTURE_BYTES: usize = 512 * 1024;

/// What the server tells the player of a solo world of the work of Claude.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum ClaudeNews {
    /// A thread that starts, or whose state changed.
    Thread(ThreadHead),
    /// The next line of a thread.
    Line { thread: ThreadId, line: ThreadLine },
    /// The player typed `/claude` alone: the threads open.
    Show,
    /// An agent asks the game for a picture of the world, seen from `from` toward `at`, answered
    /// by `ClaudeOrder::Picture` with the same `ticket`: what the player sees when it names no
    /// place.
    Look {
        ticket: u32,
        from: Option<[f32; 3]>,
        at: Option<[f32; 3]>,
        /// The thread that asked, whose transcript shows the picture; none for an agent the
        /// player runs itself (`/agent on`).
        thread: Option<ThreadId>,
    },
    /// A thread works at a place of the world: the game shows it there (Claude's spark, the
    /// builder of an agent), told as it calls a tool that names a place, and at each layer of a
    /// build it lays.
    Activity(Activity),
    /// Claude's plan for what the player asked, told whole each time Claude writes it: the steps
    /// in their order.
    Plan { steps: Vec<PlanStep> },
    /// Claude takes the hand of the player, who asked it to (`Piloting(true)`), or gives it back
    /// (`Piloting(false)`): its work done, stopped, or taken back by the player
    /// (`ClaudeOrder::TakeBack`). While it holds it, the game plays the inputs of `Pilot` in place
    /// of the player's keys and mouse, and says so on the screen.
    Piloting(bool),
    /// What Claude does with the hand of the player at this tick, as a client would make it of
    /// its keys and mouse: the moves and actions held, where the camera looks, the hotbar slot,
    /// the clicks in the inventory. The game takes it as the input of its next step, with its own
    /// numbers and times (`seq`, `time_ms`, `sim_tick`...), and sends it to the server as its own.
    Pilot(Box<crate::messages::PlayerFrameInput>),
}

/// The most steps of a plan.
pub const PLAN_STEPS: usize = 12;
/// The longest step of a plan, in characters.
pub const STEP_CHARS: usize = 80;

/// A step of Claude's plan.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PlanStep {
    /// What it is, in a few words.
    pub text: String,
    /// The agent that does it, if one does: its state is that of the step, unless `state` says.
    pub agent: Option<ThreadId>,
    /// Where it is, as Claude told it; none to follow its agent, or to be done later.
    pub state: Option<StepState>,
}

/// Where a step of the plan is.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepState {
    Todo,
    Doing,
    Done,
    Failed,
}

/// What a thread does at a place of the world.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Activity {
    pub thread: ThreadId,
    pub kind: ActivityKind,
    /// The point it works at: what it looks at or reads, the layer it lays.
    pub at: [f32; 3],
    /// The box it works on, both corners included, when it has one: the build, the box read.
    pub area: Option<([i32; 3], [i32; 3])>,
}

/// The kind of work a thread does at a place.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityKind {
    /// It takes a picture (`look`) toward `at`.
    Look,
    /// It reads the world there: blocks, terrain, a search, a chest, mobs.
    Read,
    /// It lays blocks: a build, or one of its layers as it goes up.
    Build,
    /// It fills a chest or a furnace, writes a sign, switches a lever.
    Furnish,
    /// It uses the hands of the player on a block or a mob.
    Hands,
}

/// What a thread is.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ThreadHead {
    pub id: ThreadId,
    /// The task of an agent in a few words, as Claude named it; `Claude` for `MAIN_THREAD`.
    pub title: String,
    pub state: ThreadState,
}

/// Where a thread is.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadState {
    /// It answers a message, or does its task.
    Working,
    /// It ended, and takes another message.
    Done,
    /// It could not go on: its last line tells why.
    Failed,
    /// It was stopped where it was.
    Stopped,
}

/// A line of a thread, as Claude Code's own transcript shows it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum ThreadLine {
    /// The message of the player, or the task Claude gave an agent.
    Asked(String),
    /// Text the thread wrote.
    Said(String),
    /// The thread called a tool of the bridge: its name, and what it asked, made short.
    Called { tool: String, detail: String },
    /// The answer of the tool called last: whether it did it, and what it said, made short.
    Answered { ok: bool, detail: String },
    /// The thread ended its answer, after `ms` milliseconds and `turns` turns.
    Ended { ms: u64, turns: u32 },
    /// The thread could not answer: why, in the language files.
    Failed(LangText),
    /// The thread was stopped.
    Stopped,
    /// In the thread of Claude: an agent ended, and Claude is told its report.
    AgentEnded { title: String, state: ThreadState },
}

/// What the player orders from the threads.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum ClaudeOrder {
    /// Stops a thread where it is; it goes on with its next message.
    Stop(ThreadId),
    /// Writes to a thread: at work, it reads the message on its way.
    Tell { thread: ThreadId, message: String },
    /// The picture asked by `ClaudeNews::Look`, a JPEG of at most `PICTURE_BYTES`; none when the
    /// game could not draw it.
    Picture { ticket: u32, jpeg: Option<Vec<u8>> },
    /// The player takes its hand back from Claude (a key or a click of its own while Claude held
    /// it, `ClaudeNews::Piloting`): Claude stops playing it at once, and is told.
    TakeBack,
}

impl FeatureCodec for ClaudeNews {
    const FEATURE: &'static str = CLAUDE_FEATURE;
}

impl FeatureCodec for ClaudeOrder {
    const FEATURE: &'static str = CLAUDE_FEATURE;
}
