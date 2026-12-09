//! The fragments of `changelog.d/`: one Markdown file per change, a header between two `---`
//! lines and then the text players read (`changelog.d/README.md`).

use std::{fmt, fs, path::Path};

/// The folder of the fragments, from the root of the repository.
pub const FOLDER: &str = "changelog.d";
/// The file of the folder that explains it: not a fragment.
pub const README: &str = "README.md";

/// What a change is, in the order a version's page lists the kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Feature,
    Fix,
    Balance,
    Mods,
    Perf,
}

impl Kind {
    pub const ALL: [Kind; 5] = [
        Kind::Feature,
        Kind::Fix,
        Kind::Balance,
        Kind::Mods,
        Kind::Perf,
    ];

    /// The word of a fragment's header.
    pub fn key(self) -> &'static str {
        match self {
            Kind::Feature => "feature",
            Kind::Fix => "fix",
            Kind::Balance => "balance",
            Kind::Mods => "mods",
            Kind::Perf => "perf",
        }
    }

    /// The heading of the kind on a version's page.
    pub fn heading(self) -> &'static str {
        match self {
            Kind::Feature => "New",
            Kind::Fix => "Fixes",
            Kind::Balance => "Balance",
            Kind::Mods => "Mods",
            Kind::Perf => "Performance",
        }
    }

    fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.key() == word)
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

/// One change, as its file tells it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fragment {
    /// The name of its file, the key the changes of an area are sorted by.
    pub file: String,
    pub kind: Kind,
    /// The part of the game it belongs to: lower case letters, digits and `-`.
    pub area: String,
    /// Whether it changes the network protocol.
    pub protocol: bool,
    /// The text for the players, trimmed.
    pub text: String,
}

/// Whether `name` is a well-formed name of a fragment: lower case letters, digits and `-`, then
/// `.md`.
fn is_fragment_name(name: &str) -> bool {
    name.strip_suffix(".md").is_some_and(|stem| {
        !stem.is_empty()
            && stem
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    })
}

fn is_area(word: &str) -> bool {
    !word.is_empty()
        && word
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// The fragment written as `source` in the file `file`, or what is wrong with it.
pub fn parse(file: &str, source: &str) -> Result<Fragment, String> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let mut lines = source.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return Err("the first line must be `---`, opening the header".to_string());
    }
    let (mut kind, mut area, mut protocol) = (None, None, None);
    let mut closed = false;
    for line in lines.by_ref() {
        // a `#` opens a comment, as in the example of the README
        let line = line.split('#').next().unwrap_or_default().trim();
        if line == "---" {
            closed = true;
            break;
        }
        if line.is_empty() {
            continue;
        }
        let (key, value) = line
            .split_once(':')
            .map(|(key, value)| (key.trim(), value.trim()))
            .ok_or_else(|| format!("`{line}` is not `key: value`"))?;
        let twice = match key {
            "kind" => kind
                .replace(Kind::parse(value).ok_or_else(|| {
                    format!(
                        "kind `{value}` is none of {}",
                        Kind::ALL.map(Kind::key).join(", ")
                    )
                })?)
                .is_some(),
            "area" => {
                if !is_area(value) {
                    return Err(format!(
                        "area `{value}` must be lower case letters, digits and `-`"
                    ));
                }
                area.replace(value.to_string()).is_some()
            }
            "protocol" => protocol
                .replace(match value {
                    "true" => true,
                    "false" => false,
                    _ => return Err(format!("protocol `{value}` must be true or false")),
                })
                .is_some(),
            _ => {
                return Err(format!(
                    "unknown key `{key}`: the header takes kind, area and protocol"
                ))
            }
        };
        if twice {
            return Err(format!("`{key}` is given twice"));
        }
    }
    if !closed {
        return Err("the header is not closed by a `---` line".to_string());
    }
    let text = lines.collect::<Vec<_>>().join("\n").trim().to_string();
    if text.is_empty() {
        return Err("no text after the header: say what changed for the players".to_string());
    }
    Ok(Fragment {
        file: file.to_string(),
        kind: kind.ok_or("the header has no `kind`")?,
        area: area.ok_or("the header has no `area`")?,
        protocol: protocol.unwrap_or(false),
        text,
    })
}

/// Every fragment of `<root>/changelog.d`, sorted by file name; or every error of the folder,
/// one per line, each led by its file.
pub fn read_all(root: &Path) -> Result<Vec<Fragment>, String> {
    let folder = root.join(FOLDER);
    let mut names: Vec<String> = fs::read_dir(&folder)
        .map_err(|err| format!("{}: {err}", folder.display()))?
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name != README && !name.starts_with('.'))
        .collect();
    names.sort_unstable();

    let mut fragments = Vec::new();
    let mut errors = Vec::new();
    for name in names {
        let read = if is_fragment_name(&name) {
            fs::read_to_string(folder.join(&name))
                .map_err(|err| err.to_string())
                .and_then(|source| parse(&name, &source))
        } else {
            Err(
                "a fragment is named with lower case letters, digits and `-`, then `.md`"
                    .to_string(),
            )
        };
        match read {
            Ok(fragment) => fragments.push(fragment),
            Err(error) => errors.push(format!("{FOLDER}/{name}: {error}")),
        }
    }
    if errors.is_empty() {
        Ok(fragments)
    } else {
        Err(errors.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;

    const GOOD: &str = "---\nkind: feature   # feature | fix | balance | mods | perf\narea: bedwars\nprotocol: true\n---\nEach base has a team chest.\nBoth start empty.\n";

    #[test]
    fn a_fragment_reads_its_header_and_keeps_its_text_whole() {
        let fragment = parse("2026-12-09-team-chest.md", GOOD).unwrap();

        assert_eq!(fragment.kind, Kind::Feature);
        assert_eq!(fragment.area, "bedwars");
        assert!(fragment.protocol);
        assert_eq!(
            fragment.text,
            "Each base has a team chest.\nBoth start empty."
        );
    }

    #[test]
    fn the_protocol_line_is_optional_and_a_change_does_not_touch_the_protocol_without_it() {
        let fragment = parse("a.md", "---\nkind: fix\narea: ui\n---\nText.\n").unwrap();

        assert!(!fragment.protocol);
    }

    #[test]
    fn every_kind_of_the_header_is_read_back_from_its_own_word() {
        for kind in Kind::ALL {
            let source = format!("---\nkind: {kind}\narea: ui\n---\nText.\n");
            assert_eq!(parse("a.md", &source).unwrap().kind, kind);
        }
    }

    #[test]
    fn a_broken_header_is_refused_with_what_is_wrong() {
        let cases = [
            ("kind: feature\narea: ui\n---\nText.\n", "first line"),
            ("---\nkind: feature\narea: ui\n", "not closed"),
            ("---\nkind: feature\narea: ui\nText.\n", "`Text.`"),
            ("---\nkind: tweak\narea: ui\n---\nText.\n", "tweak"),
            ("---\narea: ui\n---\nText.\n", "no `kind`"),
            ("---\nkind: fix\n---\nText.\n", "no `area`"),
            ("---\nkind: fix\narea: Bed Wars\n---\nText.\n", "Bed Wars"),
            (
                "---\nkind: fix\narea: ui\nprotocol: yes\n---\nText.\n",
                "yes",
            ),
            ("---\nkind: fix\narea: ui\nscope: x\n---\nText.\n", "scope"),
            (
                "---\nkind: fix\nkind: perf\narea: ui\n---\nText.\n",
                "twice",
            ),
            ("---\nkind: fix\narea: ui\n---\n\n  \n", "no text"),
        ];
        for (source, reason) in cases {
            let error = parse("a.md", source).unwrap_err();
            assert!(error.contains(reason), "{source:?}: {error}");
        }
    }

    #[test]
    fn the_folder_reports_every_bad_fragment_at_once_and_skips_its_readme() {
        let scratch = Scratch::new();
        scratch.write("changelog.d/README.md", "# not a fragment\n");
        scratch.write("changelog.d/2026-12-09-good.md", GOOD);
        scratch.write("changelog.d/2026-12-09-bad.md", "no header\n");
        scratch.write("changelog.d/Bad Name.md", GOOD);

        let errors = read_all(scratch.root()).unwrap_err();

        assert!(errors.contains("2026-12-09-bad.md"), "{errors}");
        assert!(errors.contains("Bad Name.md"), "{errors}");
        assert!(!errors.contains("README.md"), "{errors}");
        assert!(!errors.contains("2026-12-09-good.md"), "{errors}");
    }

    #[test]
    fn the_fragments_come_sorted_by_file_name() {
        let scratch = Scratch::new();
        for name in ["2026-12-09-b", "2026-12-08-z", "2026-12-09-a"] {
            scratch.write(&format!("changelog.d/{name}.md"), GOOD);
        }

        let fragments = read_all(scratch.root()).unwrap();

        let files: Vec<&str> = fragments.iter().map(|f| f.file.as_str()).collect();
        let mut sorted = files.clone();
        sorted.sort_unstable();
        assert_eq!(files, sorted);
        assert_eq!(files.len(), 3);
    }
}
