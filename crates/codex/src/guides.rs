//! The guides of the Codex, in `data/codex/guides/<slug>.<language>.md`: the game shows them,
//! and the wiki renders them from its export. A guide not yet translated is shown in English.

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

/// Each guide, in the order of the wiki: its slug, its English text and its French one, empty
/// while it has none. Read from the data folder the first time (`crate::set_data_dir`).
pub fn guides() -> &'static [(&'static str, &'static str, &'static str)] {
    static GUIDES: std::sync::OnceLock<Vec<(&str, &str, &str)>> = std::sync::OnceLock::new();
    GUIDES.get_or_init(|| {
        // read once for the whole process
        let read = |slug: &str, language: &str| -> &'static str {
            crate::read_data(&format!("codex/guides/{slug}.{language}.md")).leak()
        };
        SLUGS
            .iter()
            .map(|&slug| (slug, read(slug, "en"), read(slug, "fr")))
            .collect()
    })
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
