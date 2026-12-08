//! The guides of the Codex, in `data/codex/guides/<slug>.<language>.md`: the game shows them,
//! and the wiki renders them from its export. A guide not yet translated is shown in English.
//!
//! A guide of a module or a pack that may be off in a world starts with a line naming it,
//! `module: rustcraft:magic`, before its title: read apart (`Guide::module`) and left out of the
//! text, so that a world without the module does not list the guide.

/// The guides, in the order of the wiki: `<slug>.en.md` and `<slug>.fr.md` (empty while it has
/// no French text) in `codex/guides/` of the data folder.
pub const SLUGS: &[&str] = &[
    "first-day",
    "controls",
    "game-modes",
    "progression",
    "depths",
    "ores",
    "structures",
    "weather",
    "animals",
    "trading",
    "ember-mother",
    "health",
    "combat",
    "farming",
    "fishing",
    "runes",
    "spells",
    "ice-axes",
    "accessories",
    "wyverns",
    "multiplayer",
    "skyway",
    "orb",
    "commands",
];

/// A guide: its slug, its texts without the line of its module, and its module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guide {
    pub slug: &'static str,
    pub en: &'static str,
    /// Empty while it has no French text.
    pub fr: &'static str,
    /// The module or the pack it belongs to (`shared::features::ids`), from its first line
    /// `module: <id>`; `None` for a guide of the whole game.
    pub module: Option<String>,
}

/// The module a text names on its first line, `module: <id>`, and the text after that line;
/// `None` and the whole text when it names none.
pub fn split_module(text: &str) -> (Option<&str>, &str) {
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    match first.trim().strip_prefix("module:") {
        Some(id) if !id.trim().is_empty() => {
            (Some(id.trim()), rest.trim_start_matches(['\r', '\n']))
        }
        _ => (None, text),
    }
}

/// Each guide, in the order of the wiki. Read from the data folder the first time
/// (`crate::set_data_dir`).
pub fn all() -> &'static [Guide] {
    static GUIDES: std::sync::OnceLock<Vec<Guide>> = std::sync::OnceLock::new();
    GUIDES.get_or_init(|| {
        // read once for the whole process
        let read = |slug: &str, language: &str| -> &'static str {
            crate::read_data(&format!("codex/guides/{slug}.{language}.md")).leak()
        };
        SLUGS
            .iter()
            .map(|&slug| {
                let (en_module, en) = split_module(read(slug, "en"));
                let (fr_module, fr) = split_module(read(slug, "fr"));
                Guide {
                    slug,
                    en,
                    fr,
                    module: en_module.or(fr_module).map(str::to_string),
                }
            })
            .collect()
    })
}

/// Each guide, in the order of the wiki: its slug, its English text and its French one, empty
/// while it has none, without the line of its module.
pub fn guides() -> &'static [(&'static str, &'static str, &'static str)] {
    static GUIDES: std::sync::OnceLock<Vec<(&str, &str, &str)>> = std::sync::OnceLock::new();
    GUIDES.get_or_init(|| all().iter().map(|g| (g.slug, g.en, g.fr)).collect())
}

/// The module or the pack the guide `slug` belongs to, if any (`Guide::module`).
pub fn module(slug: &str) -> Option<&'static str> {
    all()
        .iter()
        .find(|guide| guide.slug == slug)
        .and_then(|guide| guide.module.as_deref())
}

/// Whether the guide `slug` is shown in a world where `enabled` says which modules and packs
/// are on: a guide of no module always is.
pub fn shown(slug: &str, enabled: impl Fn(&str) -> bool) -> bool {
    module(slug).is_none_or(enabled)
}

/// The text of the guide `slug` in `language` (`en`, `fr`), English when it has none in it.
pub fn source(slug: &str, language: &str) -> Option<&'static str> {
    let &(_, en, fr) = guides().iter().find(|(s, ..)| *s == slug)?;
    Some(if language == "fr" && !fr.trim().is_empty() {
        fr
    } else {
        en
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markup::{parse, Block};
    use crate::tables::expand;

    #[test]
    fn the_line_of_the_module_is_read_apart_from_the_text() {
        let (module, text) = split_module("module: rustcraft:magic\n# Runes\n\nText");
        assert_eq!(module, Some("rustcraft:magic"));
        assert_eq!(text, "# Runes\n\nText");
        let (module, text) = split_module("module: abyss\r\n\r\n# Wyverns");
        assert_eq!(module, Some("abyss"));
        assert_eq!(text, "# Wyverns");
        assert_eq!(
            split_module("# Title\nmodule: x"),
            (None, "# Title\nmodule: x")
        );
        assert_eq!(split_module(""), (None, ""));
        assert_eq!(split_module("module:\n# T"), (None, "module:\n# T"));
    }

    #[test]
    fn the_guides_of_a_module_off_are_not_shown() {
        assert_eq!(module("spells"), Some("rustcraft:magic"));
        assert_eq!(module("wyverns"), Some("abyss"));
        assert_eq!(module("first-day"), None);
        let core_only = |id: &str| id == "rustcraft:core";
        assert!(!shown("spells", core_only));
        assert!(shown("first-day", core_only));
        assert!(shown("spells", |_| true));
        for guide in all() {
            assert!(!guide.en.starts_with("module:"), "{}", guide.slug);
            assert!(!guide.fr.starts_with("module:"), "{}", guide.slug);
        }
    }

    /// Every guide reads in each of its languages, starts with its title, and its tables are
    /// worked out; every file of the folder is a guide.
    #[test]
    fn every_guide_reads_and_works_out_its_tables() {
        for &(slug, en, fr) in guides() {
            for (language, text) in [("en", en), ("fr", fr)] {
                if text.trim().is_empty() {
                    assert_eq!(language, "fr", "{slug} has no English text");
                    continue;
                }
                let blocks = parse(text).unwrap_or_else(|e| panic!("{slug}.{language}: {e}"));
                assert!(
                    matches!(blocks.first(), Some(Block::Heading { level: 1, .. })),
                    "{slug}.{language} starts with its title"
                );
                for block in &blocks {
                    if let Block::Computed { name, args } = block {
                        if let Err(e) = expand(name, args, language) {
                            panic!("{slug}.{language}: {{{{table {name}}}}}: {e}");
                        }
                    }
                }
            }
        }
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/codex/guides");
        for file in std::fs::read_dir(folder).unwrap() {
            let name = file.unwrap().file_name().into_string().unwrap();
            let slug = name.split('.').next().unwrap();
            assert!(SLUGS.contains(&slug), "{name} is listed in SLUGS");
        }
    }
}
