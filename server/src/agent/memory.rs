//! What Claude remembers of a world from a session to the next: a Markdown file in the folder of
//! the world (`claude/memory.md`), which the player reads and edits as they like, with the places
//! they named (and their coordinates), their tastes, what is under way and a journal of the work
//! of the agents, which writes itself. Beside it, `claude/session.json` keeps the conversation of
//! Claude (`super::threads::MAIN_THREAD`), which the first `/claude` after the world opened again
//! resumes.
//!
//! The file is read again before each change, so that what the player wrote in it meanwhile is
//! kept, and written whole through a file renamed over it. Its size is bounded: a section keeps
//! `MOST_ENTRIES` entries, the journal its last `JOURNAL_LINES` lines.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{json, Value};

/// The folder of a world that holds what Claude remembers of it.
pub const MEMORY_DIR: &str = "claude";
/// The file of the memory, in that folder.
pub const MEMORY_FILE: &str = "memory.md";
/// The file that keeps the conversation of Claude, in that folder.
pub const SESSION_FILE: &str = "session.json";
/// The lines the journal keeps, the last ones.
pub const JOURNAL_LINES: usize = 40;
/// The entries a section keeps: past them, the oldest goes.
pub const MOST_ENTRIES: usize = 40;
/// The longest name of an entry, in characters.
const KEY_CHARS: usize = 60;
/// The longest text of an entry, in characters.
const TEXT_CHARS: usize = 240;
/// The most characters of the memory Claude is given as its conversation starts.
pub const PROMPT_CHARS: usize = 8_000;

/// A section of the memory that Claude writes (`remember`); the journal writes itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    /// The places the player named, with their coordinates.
    Places,
    /// What the player likes: styles, materials, habits.
    Tastes,
    /// The work under way or planned.
    Ongoing,
}

const HEADINGS: [(&str, Option<Section>); 4] = [
    ("Places", Some(Section::Places)),
    ("Tastes", Some(Section::Tastes)),
    ("Ongoing", Some(Section::Ongoing)),
    ("Journal", None),
];

/// A place the player named.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub at: [i32; 3],
    pub note: String,
}

/// What Claude remembers of a world.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Memory {
    pub places: Vec<(String, Place)>,
    pub tastes: Vec<(String, String)>,
    pub ongoing: Vec<(String, String)>,
    pub journal: VecDeque<String>,
}

/// `text` on one line, trimmed and cut at `chars` characters.
fn one_line(text: &str, chars: usize) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").chars().take(chars).collect()
}

/// The name of an entry as it is written: one line, without the `:` that ends it.
fn key_of(key: &str) -> String {
    one_line(&key.replace(':', " "), KEY_CHARS)
}

/// Whether two names are those of the same entry, whatever their case.
fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Keeps the last `most` entries of `entries`.
fn bound<T>(entries: &mut Vec<T>, most: usize) {
    if entries.len() > most {
        entries.drain(..entries.len() - most);
    }
}

/// Sets, or takes away when `value` is none, the entry `key` of `entries`: what was done.
fn set<T>(
    entries: &mut Vec<(String, T)>,
    key: String,
    value: Option<T>,
) -> Result<&'static str, String> {
    let found = entries.iter().position(|(name, _)| same(name, &key));
    let done = match (found, value) {
        (Some(index), None) => {
            entries.remove(index);
            "forgotten"
        }
        (None, None) => return Err(format!("nothing is remembered as \"{key}\"")),
        (Some(index), Some(value)) => {
            entries[index] = (key, value);
            "changed"
        }
        (None, Some(value)) => {
            entries.push((key, value));
            "added"
        }
    };
    bound(entries, MOST_ENTRIES);
    Ok(done)
}

/// The coordinates at the start of `text`, and what follows them.
fn coordinates(text: &str) -> Option<([i32; 3], &str)> {
    let mut rest = text.trim_start();
    let mut at = [0; 3];
    for value in &mut at {
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        *value = rest[..end].trim_end_matches(',').parse().ok()?;
        rest = rest[end..].trim_start();
    }
    Some((at, rest))
}

impl Memory {
    /// Whether it remembers nothing.
    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
            && self.tastes.is_empty()
            && self.ongoing.is_empty()
            && self.journal.is_empty()
    }

    /// Reads the file `text`: the lines `- name: text` under each heading of a section, the lines
    /// `- text` of the journal. Anything else is left out.
    pub fn parse(text: &str) -> Self {
        let mut memory = Self::default();
        let mut section: Option<Option<Section>> = None;
        for line in text.lines().map(str::trim) {
            if let Some(heading) = line.strip_prefix("## ") {
                section = HEADINGS
                    .iter()
                    .find(|(name, _)| same(name, heading.trim()))
                    .map(|(_, section)| *section);
                continue;
            }
            let Some(entry) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) else {
                continue;
            };
            let Some(section) = section else {
                continue;
            };
            let Some(section) = section else {
                memory.journal.push_back(one_line(entry, TEXT_CHARS));
                continue;
            };
            let Some((key, text)) = entry.split_once(':') else {
                continue;
            };
            let key = key_of(key);
            if key.is_empty() {
                continue;
            }
            match section {
                Section::Places => {
                    if let Some((at, note)) = coordinates(text) {
                        let note = note.trim_start_matches(['—', '-']);
                        let note = one_line(note, TEXT_CHARS);
                        memory.places.push((key, Place { at, note }));
                    }
                }
                Section::Tastes => memory.tastes.push((key, one_line(text, TEXT_CHARS))),
                Section::Ongoing => memory.ongoing.push((key, one_line(text, TEXT_CHARS))),
            }
        }
        bound(&mut memory.places, MOST_ENTRIES);
        bound(&mut memory.tastes, MOST_ENTRIES);
        bound(&mut memory.ongoing, MOST_ENTRIES);
        while memory.journal.len() > JOURNAL_LINES {
            memory.journal.pop_front();
        }
        memory
    }

    /// The file, as `parse` reads it back.
    pub fn render(&self, world: &str) -> String {
        let mut text = format!(
            "# What Claude remembers of \"{world}\"\n\n\
             Edit it freely: keep the headings, one line \"- name: text\" per entry (a place: \
             \"- name: x y z note\"). The journal writes itself.\n"
        );
        self.render_sections(&mut text, self.journal.len());
        text
    }

    /// Writes the sections in `text`, with the last `journal` lines of the journal.
    fn render_sections(&self, text: &mut String, journal: usize) {
        text.push_str("\n## Places\n");
        for (key, place) in &self.places {
            let [x, y, z] = place.at;
            let note = match place.note.is_empty() {
                true => String::new(),
                false => format!(" — {}", place.note),
            };
            text.push_str(&format!("- {key}: {x} {y} {z}{note}\n"));
        }
        for (heading, entries) in [("Tastes", &self.tastes), ("Ongoing", &self.ongoing)] {
            text.push_str(&format!("\n## {heading}\n"));
            for (key, value) in entries {
                text.push_str(&format!("- {key}: {value}\n"));
            }
        }
        text.push_str("\n## Journal\n");
        let skip = self.journal.len().saturating_sub(journal);
        for line in self.journal.iter().skip(skip) {
            text.push_str(&format!("- {line}\n"));
        }
    }

    /// The memory as Claude is given it, `PROMPT_CHARS` at most: the oldest lines of the journal
    /// go first.
    pub fn for_claude(&self) -> String {
        let mut journal = self.journal.len();
        loop {
            let mut text = String::new();
            self.render_sections(&mut text, journal);
            if text.chars().count() <= PROMPT_CHARS {
                return text.trim().to_string();
            }
            if journal == 0 {
                return text.chars().take(PROMPT_CHARS).collect();
            }
            journal -= 1;
        }
    }

    /// What an agent is given: the places and the tastes, if there are some.
    pub fn for_agents(&self) -> Option<Value> {
        if self.places.is_empty() && self.tastes.is_empty() {
            return None;
        }
        let tastes: Vec<String> = self
            .tastes
            .iter()
            .map(|(key, text)| format!("{key}: {text}"))
            .collect();
        Some(json!({ "places": self.places_view(), "tastes": tastes }))
    }

    /// The places, for the tools: `name`, `at` and `note`.
    pub fn places_view(&self) -> Value {
        let places = self.places.iter().map(|(key, place)| {
            let mut view = json!({ "name": key, "at": place.at });
            if !place.note.is_empty() {
                view["note"] = json!(place.note);
            }
            view
        });
        Value::Array(places.collect())
    }

    /// Remembers `text` as the entry `key` of `section`, or forgets the entry when `text` is
    /// none or empty. A place is kept at `at`, its note being `text`; it is forgotten only when
    /// neither is given. What was done: `added`, `changed` or `forgotten`.
    pub fn remember(
        &mut self,
        section: Section,
        key: &str,
        text: Option<&str>,
        at: Option<[i32; 3]>,
    ) -> Result<&'static str, String> {
        let key = key_of(key);
        if key.is_empty() {
            return Err("give the entry a `key`".into());
        }
        let text = text
            .map(|text| one_line(text, TEXT_CHARS))
            .filter(|text| !text.is_empty());
        match section {
            Section::Places => {
                let place = match (at, text) {
                    (None, None) => None,
                    (Some(at), note) => Some(Place {
                        at,
                        note: note.unwrap_or_default(),
                    }),
                    (None, Some(note)) => {
                        let known = self.places.iter().find(|(name, _)| same(name, &key));
                        match known {
                            Some((_, place)) => Some(Place { at: place.at, note }),
                            None => return Err("a new place takes its coordinates `at`".into()),
                        }
                    }
                };
                set(&mut self.places, key, place)
            }
            Section::Tastes => set(&mut self.tastes, key, text),
            Section::Ongoing => set(&mut self.ongoing, key, text),
        }
    }

    /// Adds `line` to the journal, which keeps its last `JOURNAL_LINES` lines.
    pub fn log(&mut self, line: &str) {
        self.journal.push_back(one_line(line, TEXT_CHARS));
        while self.journal.len() > JOURNAL_LINES {
            self.journal.pop_front();
        }
    }
}

/// The memory of a world on the disk: its folder (`MEMORY_DIR` in that of the world).
#[derive(Debug, Clone)]
pub struct Store {
    pub dir: PathBuf,
    pub world: String,
}

impl Store {
    pub fn new(dir: PathBuf, world: &str) -> Self {
        Self {
            dir,
            world: world.to_string(),
        }
    }

    fn file(&self) -> PathBuf {
        self.dir.join(MEMORY_FILE)
    }

    /// What is remembered, as the file now reads: nothing when there is none.
    pub fn load(&self) -> Memory {
        std::fs::read_to_string(self.file())
            .map(|text| Memory::parse(&text))
            .unwrap_or_default()
    }

    /// Writes `memory` over the file.
    pub fn save(&self, memory: &Memory) -> std::io::Result<()> {
        super::write_private(&self.file(), &memory.render(&self.world))
    }

    /// Changes what is remembered as the file now reads, and writes it back.
    pub fn change<T>(&self, change: impl FnOnce(&mut Memory) -> T) -> std::io::Result<T> {
        let mut memory = self.load();
        let done = change(&mut memory);
        self.save(&memory)?;
        Ok(done)
    }

    /// The conversation of Claude to resume, if one was kept.
    pub fn session(&self) -> Option<String> {
        let text = std::fs::read_to_string(self.dir.join(SESSION_FILE)).ok()?;
        let value: Value = serde_json::from_str(&text).ok()?;
        let session = value["session"].as_str()?.trim();
        (!session.is_empty()).then(|| session.to_string())
    }

    /// Keeps the conversation `session` of Claude, for the next time the world opens.
    pub fn keep_session(&self, session: &str) -> std::io::Result<()> {
        let text = json!({ "session": session }).to_string();
        super::write_private(&self.dir.join(SESSION_FILE), &text)
    }
}

/// The date and time of the Unix time `ms` (UTC), as the journal writes it: `2026-12-12 14:03`.
pub fn stamp(ms: u64) -> String {
    let minutes = ms / 60_000;
    let days = (minutes / 1440) as i64;
    let (hour, minute) = ((minutes % 1440) / 60, minutes % 60);
    // days since 1970-01-01 to a civil date (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

/// The folder of the memory of the world in `world_dir`.
pub fn dir_of(world_dir: &Path) -> PathBuf {
    world_dir.join(MEMORY_DIR)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remembered() -> Memory {
        let mut memory = Memory::default();
        memory
            .remember(
                Section::Places,
                "my base",
                Some("the stone house"),
                Some([12, 64, -30]),
            )
            .unwrap();
        memory
            .remember(Section::Places, "north tower", None, Some([0, 70, -200]))
            .unwrap();
        memory
            .remember(
                Section::Tastes,
                "style",
                Some("oak and stone, steep roofs"),
                None,
            )
            .unwrap();
        memory
            .remember(Section::Ongoing, "village", Some("two houses left"), None)
            .unwrap();
        memory.log("2026-12-12 14:03 UTC · House · done · 1 2 3 → 4 5 6 · 300 blocks");
        memory
    }

    /// The bug caught: something remembered was lost or changed by writing the file and reading
    /// it back.
    #[test]
    fn a_memory_written_reads_back_the_same() {
        let memory = remembered();
        assert_eq!(Memory::parse(&memory.render("w")), memory);
    }

    /// The bug caught: the journal grew without end, in the file and in what Claude reads.
    #[test]
    fn the_journal_keeps_only_its_last_lines() {
        let mut memory = Memory::default();
        let lines = JOURNAL_LINES * 2 + 1;
        for line in 0..lines {
            memory.log(&format!("line {line}"));
        }
        assert!(memory.journal.len() <= JOURNAL_LINES);
        let last = format!("line {}", lines - 1);
        assert_eq!(memory.journal.back(), Some(&last));
        assert!(!memory.journal.contains(&"line 0".to_string()));

        // a file the player made longer is read back within the bound too
        let mut text = memory.render("w");
        for line in 0..lines {
            text.push_str(&format!("- more {line}\n"));
        }
        assert!(Memory::parse(&text).journal.len() <= JOURNAL_LINES);
    }

    /// The bug caught: a full memory made a system prompt past its bound.
    #[test]
    fn what_claude_is_given_stays_within_its_bound_and_keeps_the_last_work() {
        let mut memory = Memory::default();
        let long = "word ".repeat(TEXT_CHARS);
        for entry in 0..MOST_ENTRIES * 2 {
            let key = format!("entry {entry}");
            for section in [Section::Tastes, Section::Ongoing] {
                memory.remember(section, &key, Some(&long), None).unwrap();
            }
            let at = Some([entry as i32, 0, 0]);
            memory
                .remember(Section::Places, &key, Some(&long), at)
                .unwrap();
            memory.log(&format!("{entry} {long}"));
        }
        assert!(memory.places.len() <= MOST_ENTRIES);
        assert!(memory.for_claude().chars().count() <= PROMPT_CHARS);

        let mut small = remembered();
        small.log("the last work");
        assert!(small.for_claude().contains("the last work"));
    }

    /// The bug caught: a place named again kept its old coordinates, or one forgotten stayed.
    #[test]
    fn a_place_named_again_moves_and_one_forgotten_goes() {
        let mut memory = remembered();
        let done = memory.remember(Section::Places, "My Base", None, Some([1, 2, 3]));
        assert_eq!(done, Ok("changed"));
        let bases: Vec<&Place> = memory
            .places
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("my base"))
            .map(|(_, place)| place)
            .collect();
        assert_eq!(bases.len(), 1);
        assert_eq!(bases[0].at, [1, 2, 3]);

        assert_eq!(
            memory.remember(Section::Places, "my base", None, None),
            Ok("forgotten")
        );
        assert!(memory.places.iter().all(|(name, _)| !same(name, "my base")));
        assert!(memory
            .remember(Section::Places, "my base", None, None)
            .is_err());
        // a new place needs where it is
        assert!(memory
            .remember(Section::Places, "lake", Some("blue"), None)
            .is_err());
    }

    /// The bug caught: a change of Claude wrote over what the player had written in the file.
    #[test]
    fn a_change_keeps_what_the_player_wrote_in_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join(MEMORY_DIR), "w");
        store.save(&remembered()).unwrap();
        let file = store.dir.join(MEMORY_FILE);
        let text = std::fs::read_to_string(&file).unwrap();
        let text = text.replace("## Tastes\n", "## Tastes\n- colour: blue everywhere\n");
        std::fs::write(&file, text).unwrap();

        store
            .change(|memory| memory.remember(Section::Ongoing, "bridge", Some("half"), None))
            .unwrap()
            .unwrap();
        let memory = store.load();
        assert!(memory.tastes.iter().any(|(key, _)| key == "colour"));
        assert!(memory.ongoing.iter().any(|(key, _)| key == "bridge"));
    }

    #[test]
    fn a_kept_conversation_is_found_again() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join(MEMORY_DIR), "w");
        assert_eq!(store.session(), None);
        store.keep_session("abc").unwrap();
        assert_eq!(store.session().as_deref(), Some("abc"));
    }

    #[test]
    fn the_journal_dates_in_order() {
        let day = 86_400_000;
        assert!(stamp(0) < stamp(day));
        assert!(stamp(day * 365) < stamp(day * 366));
        assert!(stamp(0).starts_with("1970-01-01"));
    }
}
