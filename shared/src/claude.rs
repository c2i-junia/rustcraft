//! The thread of `/claude` (`docs/rfcs/agent-bridge.md`): what the server of a solo world tells
//! its player of Claude at work, line by line as Claude Code writes it, and what the player
//! orders back from the thread. Feature messages (`FeatureCodec`): the core enums stay as they
//! are.

use serde::{Deserialize, Serialize};

use crate::features::FeatureCodec;
use crate::messages::LangText;

/// The id of the feature of the thread.
pub const CLAUDE_FEATURE: &str = "rustcraft:claude";

/// What the server tells the player of a solo world of the work of Claude.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum ClaudeNews {
    /// Claude started on a message (`true`), or ended (`false`).
    Working(bool),
    /// The next line of the thread.
    Line(ThreadLine),
    /// The player typed `/claude` alone: the thread opens.
    Show,
}

/// A line of the thread, as Claude Code's own transcript shows it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum ThreadLine {
    /// The message of the player.
    Asked(String),
    /// Text Claude wrote.
    Said(String),
    /// Claude called a tool of the bridge: its name, and what it asked, made short.
    Called { tool: String, detail: String },
    /// The answer of the tool called last: whether it did it, and what it said, made short.
    Answered { ok: bool, detail: String },
    /// Claude ended its answer, after `ms` milliseconds and `turns` turns.
    Ended { ms: u64, turns: u32 },
    /// Claude could not answer: why, in the language files.
    Failed(LangText),
    /// The player stopped Claude.
    Stopped,
}

/// What the player orders from the thread.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaudeOrder {
    /// Stops Claude where it is; the conversation goes on with the next message.
    Stop,
}

impl FeatureCodec for ClaudeNews {
    const FEATURE: &'static str = CLAUDE_FEATURE;
}

impl FeatureCodec for ClaudeOrder {
    const FEATURE: &'static str = CLAUDE_FEATURE;
}
