//! Claude's plan (`plan`, Claude's tool alone): the steps of what the player asked, which the game
//! shows as a list of boxes over the threads (`ClaudeNews::Plan`). A step names the agent that does
//! it, by its number or its title, and follows that agent's state, unless Claude tells it.

use serde::Deserialize;
use serde_json::{json, Value};
use shared::claude::{ClaudeNews, PlanStep, StepState, ThreadId, PLAN_STEPS, STEP_CHARS};

/// A step as Claude writes it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub text: String,
    /// The agent that does it: its number, or its title.
    #[serde(default)]
    pub agent: Option<AgentName>,
    /// `todo`, `doing`, `done` or `failed`; none to follow the agent.
    #[serde(default)]
    pub state: Option<String>,
}

/// An agent, by its number or its title.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum AgentName {
    Number(ThreadId),
    Title(String),
}

/// The tool, Claude's alone.
pub fn tool() -> Value {
    json!({
        "name": "plan",
        "description": format!(
            "Shows the player your plan for their request: its steps in order, {PLAN_STEPS} at \
             most, each a few words in the player's language. A step an agent does names it \
             (`agent`: its number or its title) and follows its state by itself; set `state` \
             (todo, doing, done, failed) for the others. Call it again, whole, to change it."
        ),
        "inputSchema": {
            "type": "object",
            "properties": {
                "steps": {
                    "type": "array",
                    "maxItems": PLAN_STEPS,
                    "items": {
                        "type": "object",
                        "properties": {
                            "text": { "type": "string" },
                            "agent": { "type": ["integer", "string"] },
                            "state": {
                                "type": "string",
                                "enum": ["todo", "doing", "done", "failed"],
                            },
                        },
                        "required": ["text"],
                        "additionalProperties": false,
                    },
                },
            },
            "required": ["steps"],
            "additionalProperties": false,
        },
    })
}

/// The news of the plan `steps`, the agents being `agents` (their numbers and titles); or why it
/// is refused.
pub fn news(steps: &[Step], agents: &[(ThreadId, &str)]) -> Result<ClaudeNews, String> {
    if steps.len() > PLAN_STEPS {
        return Err(format!("a plan has {PLAN_STEPS} steps at most"));
    }
    let steps = steps
        .iter()
        .enumerate()
        .map(|(index, step)| {
            let at = || format!("step {}", index + 1);
            let text: String = step.text.trim().chars().take(STEP_CHARS).collect();
            if text.is_empty() {
                return Err(format!("{}: it has no text", at()));
            }
            let agent = match &step.agent {
                None => None,
                Some(name) => Some(
                    agent_of(name, agents)
                        .ok_or_else(|| format!("{}: no agent {}", at(), shown(name)))?,
                ),
            };
            let state = match step.state.as_deref() {
                None => None,
                Some("todo") => Some(StepState::Todo),
                Some("doing") => Some(StepState::Doing),
                Some("done") => Some(StepState::Done),
                Some("failed") => Some(StepState::Failed),
                Some(other) => return Err(format!("{}: no state {other}", at())),
            };
            Ok(PlanStep { text, agent, state })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ClaudeNews::Plan { steps })
}

fn shown(name: &AgentName) -> String {
    match name {
        AgentName::Number(number) => number.to_string(),
        AgentName::Title(title) => format!("\"{title}\""),
    }
}

/// The agent `name` names: by its number, or by its title, whatever its case and spaces; the last
/// started of those of that title.
fn agent_of(name: &AgentName, agents: &[(ThreadId, &str)]) -> Option<ThreadId> {
    let words = |text: &str| {
        text.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    match name {
        AgentName::Number(number) => agents.iter().find(|(id, _)| id == number).map(|a| a.0),
        AgentName::Title(title) => {
            let title = words(title);
            if let Ok(number) = title.parse::<ThreadId>() {
                return agent_of(&AgentName::Number(number), agents);
            }
            agents
                .iter()
                .rev()
                .find(|(_, t)| words(t) == title)
                .map(|a| a.0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(text: &str, agent: Option<AgentName>, state: Option<&str>) -> Step {
        Step {
            text: text.into(),
            agent,
            state: state.map(str::to_string),
        }
    }

    fn steps_of(news: ClaudeNews) -> Vec<PlanStep> {
        match news {
            ClaudeNews::Plan { steps } => steps,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_step_names_its_agent_by_number_or_by_title_whatever_its_case() {
        let agents = [(1, "Stone tower"), (2, "A small  house")];
        let steps = [
            step("the tower", Some(AgentName::Number(1)), None),
            step(
                "the house",
                Some(AgentName::Title("a small house".into())),
                None,
            ),
            step("the garden", None, Some("todo")),
        ];
        let steps = steps_of(news(&steps, &agents).unwrap());
        let agents: Vec<_> = steps.iter().map(|step| step.agent).collect();
        assert_eq!(agents, [Some(1), Some(2), None]);
        assert_eq!(steps[2].state, Some(StepState::Todo));
    }

    #[test]
    fn a_plan_that_names_no_agent_known_or_no_state_known_is_refused() {
        let agents = [(1, "Stone tower")];
        for wrong in [
            step("x", Some(AgentName::Number(7)), None),
            step("x", Some(AgentName::Title("a bridge".into())), None),
            step("x", None, Some("half")),
            step("  ", None, None),
        ] {
            assert!(
                news(std::slice::from_ref(&wrong), &agents).is_err(),
                "{wrong:?}"
            );
        }
        let long = vec![step("x", None, None); PLAN_STEPS + 1];
        assert!(news(&long, &agents).is_err());
    }

    #[test]
    fn a_long_step_is_cut() {
        let steps = steps_of(news(&[step(&"word ".repeat(100), None, None)], &[]).unwrap());
        assert!(steps[0].text.chars().count() <= STEP_CHARS);
    }

    #[test]
    fn the_tool_asks_for_what_a_step_reads() {
        let schema = &tool()["inputSchema"]["properties"]["steps"]["items"]["properties"];
        for field in ["text", "agent", "state"] {
            assert!(schema.get(field).is_some(), "{field}");
        }
        let step: Step =
            serde_json::from_value(json!({ "text": "a", "agent": "Stone tower" })).unwrap();
        assert_eq!(step.agent, Some(AgentName::Title("Stone tower".into())));
    }
}
