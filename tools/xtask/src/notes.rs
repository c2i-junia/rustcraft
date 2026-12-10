//! `cargo xtask notes [<version>]`: the notes of a GitHub release. Of a version released, its page
//! (`docs/releases/`) without its title; without a version, the fragments of `changelog.d/`, for
//! the nightly. GitHub refuses a text longer than 125,000 characters, which the fragments of a few
//! weeks pass: the notes are cut between two changes, and say so.

use crate::{
    fragments::{self, Fragment},
    protocol,
    release::{self, Version},
};
use std::{fs, path::Path};

/// The most characters of a version's page: under GitHub's limit, with room for what the workflow
/// adds.
const PAGE_LIMIT: usize = 100_000;
/// The most characters of changes in the notes of a nightly: those of the last days.
const NIGHTLY_LIMIT: usize = 30_000;

/// The notes `args` asks for, from the checkout at `root`.
pub fn notes(root: &Path, args: &[String]) -> Result<String, String> {
    match args {
        [] => {
            let fragments = fragments::read_all(root)?;
            let protocol = protocol::version(root)?.id;
            Ok(nightly(fragments, protocol, NIGHTLY_LIMIT))
        }
        [text] => {
            let version = Version::parse(text.strip_prefix('v').unwrap_or(text))
                .ok_or_else(|| format!("`{text}` is not a version (x.y or x.y.z)"))?;
            let (_, path) = release::released(root)?
                .into_iter()
                .find(|(released, _)| *released == version)
                .ok_or_else(|| format!("the version {} has no page", version.short()))?;
            let page =
                fs::read_to_string(root.join(&path)).map_err(|err| format!("{path}: {err}"))?;
            Ok(of_page(&page, &path, PAGE_LIMIT))
        }
        _ => Err(format!(
            "expected nothing or a version, got: {}",
            args.join(" ")
        )),
    }
}

/// The newest of `fragments` whose texts hold in `limit` characters, grouped as a version's page.
fn nightly(mut fragments: Vec<Fragment>, protocol: u64, limit: usize) -> String {
    let mut notes = format!("{}\n", release::protocol_line(&fragments, protocol));
    let count = fragments.len();
    // the names start with the day of the change
    fragments.sort_by(|a, b| b.file.cmp(&a.file));
    let mut length = 0;
    let kept = fragments
        .iter()
        .take_while(|fragment| {
            length += fragment.text.chars().count();
            length <= limit
        })
        .count();
    fragments.truncate(kept);
    if kept < count {
        notes.push_str(&format!(
            "\nThe newest {kept} of the {count} changes since the last stable version; \
             Settings > About lists them all in the game.\n"
        ));
    }
    notes.push_str(&release::sections(&fragments));
    notes
}

/// `page` without its title, cut before the first change that passes `limit` characters.
fn of_page(page: &str, path: &str, limit: usize) -> String {
    let body = match page.split_once('\n') {
        Some((title, body)) if title.starts_with("# ") => body,
        _ => page,
    };
    let body = body.trim();
    let Some((end, _)) = body.char_indices().nth(limit) else {
        return format!("{body}\n");
    };
    // a change is an item of a list at the start of a line; a heading left without any goes too
    let cut = body[..end].rfind("\n- ").unwrap_or(0);
    let mut kept: Vec<&str> = body[..cut].lines().collect();
    while kept
        .last()
        .is_some_and(|line| line.trim().is_empty() || line.starts_with('#'))
    {
        kept.pop();
    }
    format!(
        "{}\n\nThe notes go on in `{path}` of the sources, and in Settings > About in the game.\n",
        kept.join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fragments::Kind;

    fn fragment(file: &str, text: &str) -> Fragment {
        Fragment {
            file: file.to_string(),
            kind: Kind::Fix,
            area: "ui".to_string(),
            protocol: file.contains("protocol"),
            text: text.to_string(),
        }
    }

    #[test]
    fn the_notes_of_a_nightly_keep_the_newest_changes_that_fit() {
        let fragments = vec![
            fragment("2026-12-01-protocol.md", "The oldest."),
            fragment("2026-12-03-c.md", "The newest."),
            fragment("2026-12-02-b.md", "The middle."),
        ];
        let all = nightly(fragments.clone(), 150, 1000);
        assert!(all.contains("oldest") && all.contains("middle") && all.contains("newest"));

        let cut = nightly(fragments, 150, 25);
        assert!(cut.contains("middle") && cut.contains("newest"), "{cut}");
        assert!(!cut.contains("oldest"), "{cut}");
        // the protocol changed even when the change that says so is cut
        assert!(cut.starts_with("Network protocol 150: it changed"), "{cut}");
        assert!(cut.contains("2 of the 3 changes"), "{cut}");
    }

    #[test]
    fn a_page_too_long_is_cut_between_two_changes_and_says_where_it_goes_on() {
        let page = "# Rustcraft 0.27\n\nReleased.\n\n## New\n\n- Épée one.\n  Its end.\n\n\
                    ## Fixes\n\n- Two is longer than what is left.\n";
        let whole = of_page(page, "docs/releases/0.27.md", 1000);
        assert!(whole.starts_with("Released.") && whole.contains("Two is"));
        assert!(!whole.contains("0.27.md"));

        let cut = of_page(page, "docs/releases/0.27.md", 60);
        assert!(cut.contains("- Épée one.\n  Its end.\n"), "{cut}");
        assert!(!cut.contains("Two") && !cut.contains("## Fixes"), "{cut}");
        assert!(cut.contains("docs/releases/0.27.md"), "{cut}");
    }

    #[test]
    fn the_notes_of_the_repository_hold_in_a_github_release() {
        let root = crate::repository();
        let notes = notes(&root, &[]).unwrap();
        assert!(notes.chars().count() < 2 * NIGHTLY_LIMIT);
    }

    #[test]
    fn a_version_never_released_has_no_notes() {
        let args = ["999.0".to_string()];
        assert!(notes(&crate::repository(), &args).is_err());
    }
}
