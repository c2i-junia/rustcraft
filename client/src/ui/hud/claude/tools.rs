//! The tools the threads call, in words a player reads: the name of each in the language files
//! (`claude.tool.<name>`), and what it was asked or answered without the braces and quotes of
//! the JSON the server makes short (`server::agent::claude::call_detail`).

use serde_json::Value;

use crate::i18n::tr_known;

/// The name of `tool` for the player: its text in the language files, else its own name.
pub fn label(tool: &str) -> String {
    match tr_known(&format!("claude.tool.{tool}")) {
        Some(label) => label.to_string(),
        None => tool.replace('_', " "),
    }
}

/// `detail`, a JSON value or plain text, in words: the fields of an object as `key value`, a
/// list as its items, a text without its quotes. Anything else stays as it is.
pub fn readable(detail: &str) -> String {
    let trimmed = detail.trim();
    if !(trimmed.starts_with('{') || trimmed.starts_with('[') || trimmed.starts_with('"')) {
        return trimmed.to_string();
    }
    match serde_json::from_str::<Value>(trimmed) {
        Ok(value) => words_of(&value),
        Err(_) => trimmed.to_string(),
    }
}

fn words_of(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(words_of).collect();
            items.join(" ")
        }
        Value::Object(fields) => {
            let fields: Vec<String> = fields
                .iter()
                .filter(|(_, value)| !value.is_null())
                .map(|(key, value)| match value {
                    // a list of things is told apart from the next field
                    Value::Array(items) if items.iter().any(|item| !item.is_number()) => {
                        let items: Vec<String> = items.iter().map(words_of).collect();
                        format!("{}: {}", key.replace('_', " "), items.join(", "))
                    }
                    value => format!("{} {}", key.replace('_', " "), words_of(value)),
                })
                .collect();
            fields.join(" · ")
        }
        value => value.to_string(),
    }
}

/// What a tool's call and answer say in one line: its name, then what it asked.
pub fn summary(tool: &str, detail: &str) -> String {
    let detail = readable(detail);
    match detail.is_empty() {
        true => label(tool),
        false => format!("{} {detail}", label(tool)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_json_a_tool_was_called_with_reads_without_braces_or_quotes() {
        let words = readable(r#"{"name":"oak_log","near":[1,64,-3],"tags":["wood","log"]}"#);
        for mark in ['{', '}', '"', '['] {
            assert!(!words.contains(mark), "{words}");
        }
        for part in ["oak_log", "1 64 -3", "wood, log"] {
            assert!(words.contains(part), "{words}");
        }
    }

    #[test]
    fn a_detail_that_is_no_json_stays_as_it_is() {
        for detail in [
            "/fill 2 1 2 6 4 6 stone",
            "58 cells: glass",
            "[-14,1,-4] → [-6,6,4]",
        ] {
            assert_eq!(readable(detail), detail);
        }
        assert_eq!(readable(""), "");
    }

    #[test]
    fn a_tool_with_no_name_in_the_language_files_keeps_its_own() {
        assert_eq!(label("a_tool_nobody_knows"), "a tool nobody knows");
        assert!(!summary("a_tool_nobody_knows", "").is_empty());
    }
}
