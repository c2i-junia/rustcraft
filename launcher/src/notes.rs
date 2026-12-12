//! The release notes of a build (`notes-<version>.md`, as `cargo xtask notes` writes them):
//! `## <kind>` sections, `### <area>` under them, `- ` items with indented paragraphs.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notes {
    /// What comes before the first section: the nightly's introduction.
    pub introduction: String,
    pub sections: Vec<Section>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Section {
    /// `New`, `Changed`, `Fixed`...
    pub kind: String,
    pub areas: Vec<Area>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Area {
    /// Empty for items written straight under the kind.
    pub name: String,
    pub items: Vec<String>,
}

pub fn parse(text: &str) -> Notes {
    let mut notes = Notes::default();
    for line in text.lines() {
        if let Some(kind) = line.strip_prefix("## ") {
            notes.sections.push(Section {
                kind: kind.trim().to_string(),
                areas: Vec::new(),
            });
        } else if let Some(section) = notes.sections.last_mut() {
            if let Some(area) = line.strip_prefix("### ") {
                section.areas.push(Area {
                    name: area.trim().to_string(),
                    items: Vec::new(),
                });
            } else if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
                if section.areas.is_empty() {
                    section.areas.push(Area::default());
                }
                let area = section.areas.last_mut().unwrap();
                area.items.push(plain(item.trim()));
            } else if line.starts_with(' ') && !line.trim().is_empty() {
                // An indented paragraph goes on with the item above it
                if let Some(item) = section.areas.last_mut().and_then(|a| a.items.last_mut()) {
                    item.push(' ');
                    item.push_str(&plain(line.trim()));
                }
            }
        } else if !line.starts_with("# ")
            && (!notes.introduction.is_empty() || !line.trim().is_empty())
        {
            notes.introduction.push_str(&plain(line));
            notes.introduction.push('\n');
        }
    }
    notes.introduction = notes.introduction.trim().to_string();
    notes
}

/// Markdown as text to read: `[text](url)` gives `text`, and `**` and backticks go.
fn plain(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut rest = markdown;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        match after
            .find("](")
            .and_then(|mid| Some((mid, after[mid..].find(')')? + mid)))
        {
            Some((mid, close)) => {
                out.push_str(&rest[..open]);
                out.push_str(&after[..mid]);
                rest = &after[close + 1..];
            }
            None => {
                out.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.replace("**", "").replace('`', "")
}

#[cfg(test)]
impl Notes {
    pub fn items(&self) -> usize {
        self.sections
            .iter()
            .flat_map(|s| &s.areas)
            .map(|a| a.items.len())
            .sum()
    }
}

/// The notes of a build, kept in `cache` once read.
pub fn fetch(
    url: &str,
    cache: &std::path::Path,
    version: &str,
) -> Result<Notes, crate::net::Error> {
    let copy = cache.join(format!("notes-{version}.md"));
    if let Ok(text) = std::fs::read_to_string(&copy) {
        return Ok(parse(&text));
    }
    let text = crate::net::get_text(url)?;
    let _ = std::fs::create_dir_all(cache);
    let _ = std::fs::write(&copy, &text);
    Ok(parse(&text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_areas_items_and_their_paragraphs_are_read() {
        let notes = parse(
            "The build of tonight.\n\n## New\n\n### Abyss\n\n- Falls are real water.\n\n  They push you down.\n- Swifts.\n\n### Launcher\n\n- A launcher.\n\n## Fixed\n\n- A crash.\n",
        );
        assert_eq!(notes.introduction, "The build of tonight.");
        assert_eq!(notes.sections.len(), 2);
        let abyss = &notes.sections[0].areas[0];
        assert_eq!(abyss.name, "Abyss");
        assert_eq!(abyss.items[0], "Falls are real water. They push you down.");
        assert_eq!(notes.sections[1].areas[0].name, "");
        assert_eq!(notes.items(), 4);
    }

    #[test]
    fn markdown_is_read_as_plain_text() {
        let notes = parse(
            "**0.27.0-nightly.1**, built from [`ba8bab0`](https://x/commit/ba8): [a] link.\n\n## New\n\n- Press `Tab` [here](u).\n",
        );
        assert_eq!(
            notes.introduction,
            "0.27.0-nightly.1, built from ba8bab0: [a] link."
        );
        assert_eq!(notes.sections[0].areas[0].items[0], "Press Tab here.");
    }
}
