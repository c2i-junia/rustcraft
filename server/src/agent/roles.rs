//! The parts the threads of `/claude` play (`Role`), and the settings the player gives them
//! without building the game again: `<game folder>/agent/claude.json`, written with its defaults
//! the first time the bridge opens for Claude and read again as each thread starts.
//!
//! ```json
//! { "models": { "claude": null, "agents": "sonnet", "inspector": "haiku" }, "inspection": true }
//! ```
//!
//! A model is what `claude --model` takes (an alias such as `opus`, `sonnet`, `haiku`, or a full
//! name); `null` leaves the default of the CLI. `inspection` sends an inspector after each agent
//! that built.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The file of the settings, in the folder of the bridge (`super::AGENT_DIR`).
pub const SETTINGS_FILE: &str = "claude.json";
/// The longest name of a model.
const MODEL_CHARS: usize = 100;

/// The part a thread plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Claude, who talks with the player and directs the others.
    Claude,
    /// An agent that does a task in the world.
    Agent,
    /// An inspector that looks at what an agent built, and has it corrected.
    Inspector,
}

/// The model of each part: none for the default of the CLI.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Models {
    pub claude: Option<String>,
    pub agents: Option<String>,
    pub inspector: Option<String>,
}

/// What the player set for the threads of `/claude`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub models: Models,
    /// Whether an inspector looks at the work of each agent that built.
    pub inspection: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            models: Models::default(),
            inspection: true,
        }
    }
}

/// The settings file in the folder `dir` of the bridge.
pub fn settings_file(dir: &Path) -> PathBuf {
    dir.join(SETTINGS_FILE)
}

/// Whether `model` may be handed to `--model`: a name of letters, digits and `-._:[]@/`.
fn is_model(model: &str) -> bool {
    let allowed = |c: char| c.is_ascii_alphanumeric() || "-._:[]@/".contains(c);
    (1..=MODEL_CHARS).contains(&model.len()) && model.chars().all(allowed)
}

impl Settings {
    /// The settings in the folder `dir` of the bridge: the defaults when there are none, or when
    /// the file cannot be read (told in the log).
    pub fn load(dir: &Path) -> Self {
        let file = settings_file(dir);
        let Ok(text) = std::fs::read_to_string(&file) else {
            return Self::default();
        };
        serde_json::from_str(&text).unwrap_or_else(|err| {
            bevy::log::warn!("{}: {err}; the defaults are used", file.display());
            Self::default()
        })
    }

    /// Writes the default settings in the folder `dir`, for the player to find and change,
    /// unless there are some.
    pub fn write_default(dir: &Path) -> std::io::Result<()> {
        let file = settings_file(dir);
        if file.exists() {
            return Ok(());
        }
        let text = serde_json::to_string_pretty(&Self::default()).unwrap_or_default();
        super::write_private(&file, &text)
    }

    /// The model of the part `role`, if one was set and is a name the CLI may take.
    pub fn model(&self, role: Role) -> Option<String> {
        let model = match role {
            Role::Claude => &self.models.claude,
            Role::Agent => &self.models.agents,
            Role::Inspector => &self.models.inspector,
        };
        let model = model.as_deref()?.trim();
        if !is_model(model) {
            bevy::log::warn!("{SETTINGS_FILE}: {model:?} is no name of a model; left out");
            return None;
        }
        Some(model.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bug caught: without a file, or with a broken one, a model was passed that the player
    /// never chose, or the inspection was off.
    #[test]
    fn without_settings_the_cli_chooses_and_inspection_is_on() {
        let dir = tempfile::tempdir().unwrap();
        let settings = Settings::load(dir.path());
        for role in [Role::Claude, Role::Agent, Role::Inspector] {
            assert_eq!(settings.model(role), None);
        }
        assert!(settings.inspection);
        std::fs::write(settings_file(dir.path()), "{ not json").unwrap();
        assert_eq!(Settings::load(dir.path()), Settings::default());
    }

    /// The bug caught: the model of a part went to another, or a value that is no name went to
    /// the command line.
    #[test]
    fn each_part_gets_its_own_model_and_a_wrong_name_none() {
        let dir = tempfile::tempdir().unwrap();
        Settings::write_default(dir.path()).unwrap();
        assert_eq!(Settings::load(dir.path()), Settings::default());
        let text = r#"{ "models": { "agents": "sonnet", "inspector": "a b --x" } }"#;
        std::fs::write(settings_file(dir.path()), text).unwrap();
        let settings = Settings::load(dir.path());
        assert_eq!(settings.model(Role::Agent).as_deref(), Some("sonnet"));
        assert_eq!(settings.model(Role::Claude), None);
        assert_eq!(settings.model(Role::Inspector), None);
        // a file that names only some fields keeps the defaults of the others
        assert!(settings.inspection);
        // and the default file is never written over the player's
        Settings::write_default(dir.path()).unwrap();
        assert_eq!(Settings::load(dir.path()), settings);
    }
}
