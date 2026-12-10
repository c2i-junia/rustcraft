//! `cargo xtask release <version>`: the fragments of `changelog.d/` become the page of a
//! version, `CHANGELOG.md` is generated again and the workspace takes the version. In
//! the working tree only: no commit, no tag, no pull request.

use crate::{
    fragments::{self, Fragment, Kind},
    protocol,
};
use std::{
    fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

/// The pages of the versions, from the root of the repository; the older ones are in its
/// `archive/`.
pub const RELEASES: &str = "docs/releases";
const ARCHIVE: &str = "docs/releases/archive";
const INDEX: &str = "docs/releases/README.md";
const CHANGELOG: &str = "CHANGELOG.md";
/// How many versions `CHANGELOG.md` holds.
const RECENT: usize = 5;
/// A version of the game: `x.y.z`, written `x.y` when `z` is 0, as the tags are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u32, u32, u32);

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let mut numbers = text.split('.').map(|part| {
            (!part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
                .then(|| part.parse::<u32>().ok())
                .flatten()
        });
        let version = Self(
            numbers.next()??,
            numbers.next()??,
            numbers.next().unwrap_or(Some(0))?,
        );
        numbers.next().is_none().then_some(version)
    }

    /// As the pages and the tags name it: `0.27`, `0.27.1`.
    pub fn short(&self) -> String {
        match self.2 {
            0 => format!("{}.{}", self.0, self.1),
            patch => format!("{}.{}.{patch}", self.0, self.1),
        }
    }

    /// As the manifests write it: `0.27.0`.
    pub fn full(&self) -> String {
        format!("{}.{}.{}", self.0, self.1, self.2)
    }
}

/// What `release` was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub version: Version,
    /// The day of the release, `YYYY-MM-DD`; today (UTC) when not given.
    pub date: Option<String>,
    /// A few sentences that open the page: what the version is about.
    pub summary: Option<String>,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let mut version = None;
        let (mut date, mut summary) = (None, None);
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let mut value = |name: &str| {
                args.next()
                    .cloned()
                    .ok_or_else(|| format!("{name} takes a value"))
            };
            match arg.as_str() {
                "--date" => {
                    let day = value("--date")?;
                    if !is_date(&day) {
                        return Err(format!("--date `{day}` is not YYYY-MM-DD"));
                    }
                    date = Some(day);
                }
                "--summary" => summary = Some(value("--summary")?),
                flag if flag.starts_with('-') => return Err(format!("unknown option `{flag}`")),
                text if version.is_none() => {
                    let text = text.strip_prefix('v').unwrap_or(text);
                    version = Some(
                        Version::parse(text)
                            .ok_or_else(|| format!("`{text}` is not a version (x.y or x.y.z)"))?,
                    );
                }
                extra => return Err(format!("unexpected argument `{extra}`")),
            }
        }
        Ok(Self {
            version: version.ok_or("release takes a version: cargo xtask release 0.27.0")?,
            date,
            summary,
        })
    }
}

fn is_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 10
        && bytes.iter().enumerate().all(|(index, byte)| match index {
            4 | 7 => *byte == b'-',
            _ => byte.is_ascii_digit(),
        })
}

/// Today in UTC, `YYYY-MM-DD`, from the days since 1970 (the civil calendar of Howard Hinnant).
fn today() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    date_of_days((seconds / 86_400) as i64)
}

fn date_of_days(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// An area as a heading: `official-network` reads "Official network".
fn area_heading(area: &str) -> String {
    let words = area.replace('-', " ");
    let mut letters = words.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => words,
    }
}

/// The changes of `fragments` as the sections of a page: a `##` per kind, in the order of
/// `Kind::ALL`, a `###` per area in alphabetical order, and under it the changes, the newest
/// file first.
pub fn sections(fragments: &[Fragment]) -> String {
    let mut sorted: Vec<&Fragment> = fragments.iter().collect();
    sorted.sort_by(|a, b| {
        (a.kind, &a.area)
            .cmp(&(b.kind, &b.area))
            .then_with(|| b.file.cmp(&a.file))
    });
    let mut out = String::new();
    let mut last: Option<(Kind, &str)> = None;
    for fragment in sorted {
        if last.map(|(kind, _)| kind) != Some(fragment.kind) {
            out.push_str(&format!("\n## {}\n", fragment.kind.heading()));
        }
        if last != Some((fragment.kind, fragment.area.as_str())) {
            out.push_str(&format!("\n### {}\n\n", area_heading(&fragment.area)));
        }
        last = Some((fragment.kind, fragment.area.as_str()));
        // a text of several lines or paragraphs stays one item of the list
        let mut lines = fragment.text.lines();
        out.push_str(&format!("- {}\n", lines.next().unwrap_or_default()));
        for line in lines {
            if line.trim().is_empty() {
                out.push('\n');
            } else {
                out.push_str(&format!("  {line}\n"));
            }
        }
    }
    out
}

/// The line of a page about the network protocol.
pub fn protocol_line(fragments: &[Fragment], protocol: u64) -> String {
    if fragments.iter().any(|fragment| fragment.protocol) {
        format!(
            "Network protocol {protocol}: it changed, a game and a server of an earlier version \
             do not join this one."
        )
    } else {
        format!("Network protocol {protocol}.")
    }
}

/// The page of the version `title` made of `fragments`.
fn page(
    title: &str,
    dated: &str,
    summary: Option<&str>,
    fragments: &[Fragment],
    protocol: u64,
) -> String {
    let mut page = format!(
        "# Rustcraft {title}\n\n{dated} {}\n",
        protocol_line(fragments, protocol)
    );
    if let Some(summary) = summary.map(str::trim).filter(|summary| !summary.is_empty()) {
        page.push_str(&format!("\n{summary}\n"));
    }
    page.push_str(&sections(fragments));
    page
}

/// What the next version would say, for `cargo xtask changelog`.
pub fn preview(fragments: &[Fragment], protocol: u64) -> String {
    if fragments.is_empty() {
        return format!(
            "No fragment in {}/: nothing to release.\n",
            fragments::FOLDER
        );
    }
    let count = fragments.len();
    page(
        "(next version)",
        &format!("Not released: {count} change(s) in {}/.", fragments::FOLDER),
        None,
        fragments,
        protocol,
    )
}

/// The versions that have a page, with the path of each from the root, the newest first.
pub fn released(root: &Path) -> Result<Vec<(Version, String)>, String> {
    let mut pages = Vec::new();
    for folder in [RELEASES, ARCHIVE] {
        let Ok(entries) = fs::read_dir(root.join(folder)) else {
            continue;
        };
        for entry in entries.filter_map(|entry| entry.ok()) {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(version) = name.strip_suffix(".md").and_then(Version::parse) else {
                continue;
            };
            pages.push((version, format!("{folder}/{name}")));
        }
    }
    pages.sort_by(|a, b| b.cmp(a));
    if let Some(pair) = pages.windows(2).find(|pair| pair[0].0 == pair[1].0) {
        return Err(format!(
            "the version {} has two pages: {} and {}",
            pair[0].0.short(),
            pair[0].1,
            pair[1].1
        ));
    }
    Ok(pages)
}

/// `page` with each of its headings one level deeper, to sit under the title of another
/// document.
fn demoted(page: &str) -> String {
    let mut out = String::new();
    let mut fenced = false;
    for line in page.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        if !fenced && line.starts_with('#') {
            out.push('#');
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// `CHANGELOG.md` for the versions `pages` (the newest first), whose pages `read` gives.
fn changelog(
    pages: &[(Version, String)],
    read: impl Fn(&str) -> Result<String, String>,
) -> Result<String, String> {
    let mut out = format!(
        "# Changelog\n\
         \n\
         <!-- Generated by `cargo xtask release`: do not edit. A change is announced by a file\n\
         in {folder}/ (see its README.md), never here. -->\n\
         \n\
         What changed for players and operators in the last {RECENT} versions of Rustcraft. Every\n\
         version has its page in [`{RELEASES}/`]({INDEX}). What the next version will bring is in\n\
         [`{folder}/`]({folder}/): `just xtask changelog` prints it.\n",
        folder = fragments::FOLDER,
    );
    for (_, path) in pages.iter().take(RECENT) {
        out.push('\n');
        out.push_str(demoted(read(path)?.trim()).trim_end());
        out.push('\n');
    }
    if pages.len() > RECENT {
        out.push_str(&format!(
            "\n## Older versions\n\n{} older versions, back to {}: [`{RELEASES}/`]({INDEX}).\n",
            pages.len() - RECENT,
            pages
                .last()
                .map(|(version, _)| version.short())
                .unwrap_or_default(),
        ));
    }
    Ok(out)
}

/// The index of every version, beside the pages.
fn index(pages: &[(Version, String)]) -> String {
    let mut out = "# Versions of Rustcraft\n\
         \n\
         <!-- Generated by `cargo xtask release`: do not edit. -->\n\
         \n\
         One page per version, the newest first. The last ones are also in\n\
         [`CHANGELOG.md`](../../CHANGELOG.md).\n\n"
        .to_string();
    for (version, path) in pages {
        let relative = path.strip_prefix("docs/releases/").unwrap_or(path);
        out.push_str(&format!("- [Rustcraft {}]({relative})\n", version.short()));
    }
    out
}

/// Regenerates `CHANGELOG.md` and the index of the versions from the pages under `root`.
pub fn write_changelog(root: &Path) -> Result<(), String> {
    let pages = released(root)?;
    let read =
        |path: &str| fs::read_to_string(root.join(path)).map_err(|err| format!("{path}: {err}"));
    write(root, CHANGELOG, &changelog(&pages, read)?)?;
    write(root, INDEX, &index(&pages))
}

fn write(root: &Path, relative: &str, text: &str) -> Result<(), String> {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| format!("{}: {err}", parent.display()))?;
    }
    fs::write(&path, text).map_err(|err| format!("{relative}: {err}"))
}

/// `manifest` with the `version = "…"` of its `[table]` set to `version`; nothing when the table
/// has no such line (it inherits it, or does not exist).
fn with_version(manifest: &str, table: &str, version: &str) -> Option<String> {
    let header = format!("[{table}]");
    let mut inside = false;
    let mut done = false;
    let mut out = String::with_capacity(manifest.len());
    for line in manifest.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            inside = trimmed == header;
        } else if inside && !done {
            let key = trimmed.split('=').next().unwrap_or_default().trim();
            if key == "version" && trimmed.contains('"') {
                let ending = if line.ends_with('\n') { "\n" } else { "" };
                out.push_str(&format!("version = \"{version}\"{ending}"));
                done = true;
                continue;
            }
        }
        out.push_str(line);
    }
    done.then_some(out)
}

/// `lock` with the version of its package `name` set to `version`; nothing when the lock has no
/// such package.
fn with_locked_version(lock: &str, name: &str, version: &str) -> Option<String> {
    let wanted = format!("name = \"{name}\"");
    let mut after_name = false;
    let mut done = false;
    let mut out = String::with_capacity(lock.len());
    for line in lock.split_inclusive('\n') {
        if after_name && line.starts_with("version = ") {
            out.push_str(&format!("version = \"{version}\"\n"));
            done = true;
        } else {
            out.push_str(line);
        }
        after_name = !done && line.trim_end() == wanted;
    }
    done.then_some(out)
}

/// The packages of the workspace `manifest` (the root's) that take its version
/// (`version.workspace = true`), from the manifests of its members.
fn versioned_packages(root: &Path, manifest: &str) -> Result<Vec<String>, String> {
    let members = manifest
        .split_once("members = [")
        .and_then(|(_, rest)| rest.split_once(']'))
        .map(|(members, _)| members)
        .ok_or("Cargo.toml: no `members = [` in [workspace]")?;
    let mut names = Vec::new();
    // what is between two quotes: every second piece
    for member in members.split('"').skip(1).step_by(2) {
        let path = format!("{member}/Cargo.toml");
        let text = fs::read_to_string(root.join(&path)).map_err(|err| format!("{path}: {err}"))?;
        let mut lines = text.lines().map(str::trim);
        if !lines.clone().any(|line| line == "version.workspace = true") {
            continue;
        }
        let name = lines
            .find_map(|line| line.strip_prefix("name = \"")?.strip_suffix('"'))
            .ok_or_else(|| format!("{path}: no name"))?;
        names.push(name.to_string());
    }
    Ok(names)
}

/// Sets the version of the game, `[workspace.package]` of the root's manifest, and that of the
/// packages that take it in `Cargo.lock` (the builds of the packages refuse a lock to update).
/// Returns the files changed.
fn set_version(root: &Path, version: &Version) -> Result<Vec<String>, String> {
    let full = version.full();
    let read =
        |path: &str| fs::read_to_string(root.join(path)).map_err(|err| format!("{path}: {err}"));
    let manifest = read("Cargo.toml")?;
    let updated = with_version(&manifest, "workspace.package", &full)
        .ok_or("Cargo.toml: no version in [workspace.package]")?;
    let mut lock = read("Cargo.lock")?;
    for name in versioned_packages(root, &manifest)? {
        lock = with_locked_version(&lock, &name, &full)
            .ok_or_else(|| format!("Cargo.lock: no package {name}"))?;
    }
    write(root, "Cargo.toml", &updated)?;
    write(root, "Cargo.lock", &lock)?;
    Ok(vec!["Cargo.toml".to_string(), "Cargo.lock".to_string()])
}

/// Assembles the version `options.version` in the checkout at `root`. Returns what was done, to
/// print.
pub fn release(root: &Path, options: &Options) -> Result<String, String> {
    let version = options.version;
    let fragments = fragments::read_all(root)?;
    if fragments.is_empty() {
        return Err(format!(
            "no fragment in {}/: nothing to release",
            fragments::FOLDER
        ));
    }
    let pages = released(root)?;
    if let Some((_, path)) = pages.iter().find(|(released, _)| *released == version) {
        return Err(format!(
            "the version {} is already released: {path}",
            version.short()
        ));
    }
    if let Some((newest, _)) = pages.first().filter(|(newest, _)| *newest > version) {
        return Err(format!(
            "the version {} is older than the last one released, {}",
            version.short(),
            newest.short()
        ));
    }
    let protocol = protocol::version(root)?.id;
    let date = options.date.clone().unwrap_or_else(today);

    let page_path = format!("{RELEASES}/{}.md", version.short());
    let text = page(
        &version.short(),
        &format!("Released on {date}."),
        options.summary.as_deref(),
        &fragments,
        protocol,
    );
    // the one step that can still refuse comes first: nothing is half written
    let manifests = set_version(root, &version)?;
    write(root, &page_path, &text)?;
    write_changelog(root)?;
    protocol::write_page(root, false)?;
    for fragment in &fragments {
        let path = root.join(fragments::FOLDER).join(&fragment.file);
        fs::remove_file(&path).map_err(|err| format!("{}: {err}", path.display()))?;
    }

    Ok(format!(
        "Rustcraft {short}: {count} change(s) assembled.\n\
         \x20 wrote    {page_path}\n\
         \x20 wrote    {CHANGELOG}, {INDEX}, {protocol_page}\n\
         \x20 version  {full} in {manifests}\n\
         \x20 removed  {count} fragment(s) of {folder}/\n\
         Nothing was committed, tagged or pushed. Next: read the diff, commit it as\n\
         `release: {short}`, and tag v{short} once it is on main.",
        short = version.short(),
        full = version.full(),
        count = fragments.len(),
        manifests = manifests.join(", "),
        folder = fragments::FOLDER,
        protocol_page = protocol::PAGE,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;

    fn fragment(kind: &str, area: &str, text: &str) -> String {
        format!("---\nkind: {kind}\narea: {area}\n---\n{text}\n")
    }

    /// A checkout with the game at 0.26.0, six versions released and three fragments.
    fn checkout() -> Scratch {
        let scratch = Scratch::new();
        scratch.write(
            "Cargo.toml",
            "[workspace]\nmembers = [\n    \"client\",\n    \"server\",\n    \"tool\",\n]\n\n\
             [workspace.package]\nversion = \"0.26.0\"\nedition = \"2021\"\n\n\
             [workspace.dependencies]\nserde = { version = \"1.0.210\" }\n",
        );
        for (name, version) in [
            ("client", "version.workspace = true"),
            ("server", "version.workspace = true"),
            ("tool", "version = \"0.0.0\""),
        ] {
            scratch.write(
                &format!("{name}/Cargo.toml"),
                &format!(
                    "[package]\nname = \"{name}\"\n{version}\n\n[dependencies]\nserde.workspace = true\n"
                ),
            );
        }
        scratch.write(
            "Cargo.lock",
            "[[package]]\nname = \"client\"\nversion = \"0.26.0\"\n\n\
             [[package]]\nname = \"serde\"\nversion = \"1.0.210\"\n\n\
             [[package]]\nname = \"server\"\nversion = \"0.26.0\"\n\n\
             [[package]]\nname = \"tool\"\nversion = \"0.0.0\"\n",
        );
        scratch.write(
            "crates/protocol/changes/0001-baseline-149.md",
            "# Baseline: protocol 149\n",
        );
        for minor in 21..=26 {
            scratch.write(
                &format!("docs/releases/archive/0.{minor}.md"),
                &format!(
                    "# Rustcraft 0.{minor}\n\nReleased before.\n\n## Changes\n\n- Old {minor}.\n"
                ),
            );
        }
        scratch.write("changelog.d/README.md", "# The fragments\n");
        scratch.write(
            "changelog.d/2026-12-08-bots-ledge.md",
            &fragment("fix", "bots", "Bots no longer walk off a ledge."),
        );
        scratch.write(
            "changelog.d/2026-12-09-ender-chest.md",
            &fragment(
                "feature",
                "bedwars",
                "Each base has an ender chest.\nIt starts empty.",
            ),
        );
        scratch.write(
            "changelog.d/2026-12-09-party-same-team.md",
            "---\nkind: feature\narea: official-network\nprotocol: true\n---\nA party plays in one team.\n",
        );
        scratch
    }

    fn options(version: &str) -> Options {
        Options {
            version: Version::parse(version).unwrap(),
            date: Some("2026-12-24".to_string()),
            summary: Some("Bed Wars grows.".to_string()),
        }
    }

    /// Where `needle` starts in `text`; the test fails when it is not there.
    fn at(text: &str, needle: &str) -> usize {
        text.find(needle)
            .unwrap_or_else(|| panic!("{needle:?} is not in:\n{text}"))
    }

    #[test]
    fn a_release_writes_the_page_grouped_by_kind_then_area() {
        let scratch = checkout();

        release(scratch.root(), &options("0.27.0")).unwrap();

        let page = scratch.read("docs/releases/0.27.md");
        assert!(page.starts_with("# Rustcraft 0.27\n"), "{page}");
        at(&page, "Released on 2026-12-24.");
        at(&page, "Bed Wars grows.");
        // the features before the fixes, and within the features the areas in order
        let new = at(&page, "## New");
        let bedwars = at(&page, "### Bedwars");
        let network = at(&page, "### Official network");
        let fixes = at(&page, "## Fixes");
        assert!(
            new < bedwars && bedwars < network && network < fixes,
            "{page}"
        );
        assert!(at(&page, "- A party plays in one team.") > network);
        assert!(at(&page, "- Bots no longer walk off a ledge.") > fixes);
        // a text of two lines stays one item
        at(
            &page,
            "- Each base has an ender chest.\n  It starts empty.\n",
        );
    }

    #[test]
    fn a_release_says_when_the_protocol_changed_and_its_number() {
        let scratch = checkout();

        release(scratch.root(), &options("0.27")).unwrap();

        let page = scratch.read("docs/releases/0.27.md");
        at(&page, "Network protocol 149: it changed");
    }

    #[test]
    fn a_release_consumes_the_fragments_and_keeps_the_readme_of_the_folder() {
        let scratch = checkout();

        release(scratch.root(), &options("0.27.0")).unwrap();

        assert!(scratch.exists("changelog.d/README.md"));
        assert!(fragments::read_all(scratch.root()).unwrap().is_empty());
        // nothing left to release: a second run changes nothing
        let again = release(scratch.root(), &options("0.28.0")).unwrap_err();
        assert!(again.contains("nothing to release"), "{again}");
        assert!(!scratch.exists("docs/releases/0.28.md"));
    }

    #[test]
    fn a_release_sets_the_version_of_the_workspace_and_leaves_the_rest_alone() {
        let scratch = checkout();

        release(scratch.root(), &options("0.27.1")).unwrap();

        let root = scratch.read("Cargo.toml");
        at(&root, "[workspace.package]\nversion = \"0.27.1\"\nedition");
        at(&root, "serde = { version = \"1.0.210\" }");
        // the lock follows for the packages that take the version, and for them only
        let lock = scratch.read("Cargo.lock");
        at(&lock, "name = \"client\"\nversion = \"0.27.1\"\n");
        at(&lock, "name = \"server\"\nversion = \"0.27.1\"\n");
        at(&lock, "name = \"tool\"\nversion = \"0.0.0\"\n");
        at(&lock, "name = \"serde\"\nversion = \"1.0.210\"\n");
        at(&scratch.read("tool/Cargo.toml"), "version = \"0.0.0\"");
        assert!(scratch.exists("docs/releases/0.27.1.md"));
    }

    #[test]
    fn the_lock_of_the_repository_has_every_package_that_takes_the_version() {
        // a manifest written another way would leave the lock behind at the next release
        let root = crate::repository();
        let manifest = fs::read_to_string(root.join("Cargo.toml")).unwrap();
        let lock = fs::read_to_string(root.join("Cargo.lock")).unwrap();
        let version = crate::game_version::workspace_version(&manifest).unwrap();
        let names = versioned_packages(&root, &manifest).unwrap();
        assert!(names.iter().any(|name| name == "client"), "{names:?}");
        for name in names {
            at(
                &lock,
                &format!("name = \"{name}\"\nversion = \"{version}\"\n"),
            );
        }
    }

    #[test]
    fn the_changelog_holds_the_last_versions_and_points_to_the_older_ones() {
        let scratch = checkout();

        release(scratch.root(), &options("0.27.0")).unwrap();

        let changelog = scratch.read("CHANGELOG.md");
        let titles: Vec<&str> = changelog
            .lines()
            .filter(|line| line.starts_with("## Rustcraft "))
            .collect();
        assert_eq!(titles.len(), RECENT, "{titles:?}");
        assert_eq!(titles[0], "## Rustcraft 0.27");
        // the newest first, and each heading of a page one level under the title
        assert!(
            titles.windows(2).all(|pair| pair[0] > pair[1]),
            "{titles:?}"
        );
        at(&changelog, "### New");
        at(&changelog, "#### Bedwars");
        assert!(
            !changelog.contains("Old 21."),
            "0.21 is among the older ones"
        );
        at(&changelog, "## Older versions");
        at(&changelog, "docs/releases/README.md");

        let index = scratch.read("docs/releases/README.md");
        at(&index, "(0.27.md)");
        at(&index, "(archive/0.21.md)");
        assert!(at(&index, "0.27.md") < at(&index, "archive/0.26.md"));
    }

    #[test]
    fn a_version_already_released_or_older_than_the_last_is_refused_and_nothing_changes() {
        let scratch = checkout();

        let taken = release(scratch.root(), &options("0.26")).unwrap_err();
        let older = release(scratch.root(), &options("0.25.3")).unwrap_err();

        assert!(taken.contains("already released"), "{taken}");
        assert!(older.contains("older"), "{older}");
        assert_eq!(fragments::read_all(scratch.root()).unwrap().len(), 3);
        assert!(!scratch.exists("CHANGELOG.md"));
        at(&scratch.read("Cargo.toml"), "version = \"0.26.0\"");
    }

    #[test]
    fn a_bad_fragment_stops_the_release_before_anything_is_written() {
        let scratch = checkout();
        scratch.write(
            "changelog.d/2026-12-09-broken.md",
            "---\nkind: nope\narea: ui\n---\nText.\n",
        );

        let error = release(scratch.root(), &options("0.27.0")).unwrap_err();

        assert!(error.contains("2026-12-09-broken.md"), "{error}");
        assert!(!scratch.exists("docs/releases/0.27.md"));
        assert!(scratch.exists("changelog.d/2026-12-09-ender-chest.md"));
    }

    #[test]
    fn the_preview_shows_every_fragment_and_writes_nothing() {
        let scratch = checkout();
        let fragments = fragments::read_all(scratch.root()).unwrap();

        let preview = preview(&fragments, 150);

        for fragment in &fragments {
            at(&preview, fragment.text.lines().next().unwrap());
        }
        assert!(!scratch.exists("CHANGELOG.md"));
        assert_eq!(fragments::read_all(scratch.root()).unwrap(), fragments);
    }

    #[test]
    fn versions_are_read_compared_and_written_as_the_tags_are() {
        let parse = |text| Version::parse(text);

        assert_eq!(parse("0.27").unwrap().full(), "0.27.0");
        assert_eq!(parse("0.27.0").unwrap().short(), "0.27");
        assert_eq!(parse("0.27.1").unwrap().short(), "0.27.1");
        assert!(parse("0.9").unwrap() < parse("0.10").unwrap());
        assert!(parse("0.27").unwrap() < parse("0.27.1").unwrap());
        for bad in [
            "", "1", "0.27.0.1", "0.x", "0..1", "v0.27", "0.27-rc1", "+1.2",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_options_take_a_version_a_date_and_a_summary_and_refuse_the_rest() {
        let args = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();

        let parsed =
            Options::parse(&args(&["v0.27", "--date", "2026-12-24", "--summary", "S."])).unwrap();
        assert_eq!(
            parsed,
            Options {
                summary: Some("S.".to_string()),
                ..options("0.27")
            }
        );
        for bad in [
            &["--date", "2026-12-24"][..],
            &["0.27", "--date", "24.12.2026"],
            &["0.27", "--tag"],
            &["0.27", "0.28"],
            &["0.27", "--summary"],
            &["latest"],
        ] {
            assert!(Options::parse(&args(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_days_since_1970_give_the_date_of_the_calendar() {
        assert_eq!(date_of_days(0), "1970-01-01");
        assert_eq!(date_of_days(11_016), "2000-02-29");
        assert_eq!(date_of_days(19_723), "2024-01-01");
        assert_eq!(date_of_days(19_782), "2024-02-29");
    }

    #[test]
    fn a_code_block_of_a_page_keeps_its_lines_when_the_headings_go_one_level_down() {
        let page = "# Title\n\n```\n# a comment of a shell\n```\n\n## Section\n";

        assert_eq!(
            demoted(page),
            "## Title\n\n```\n# a comment of a shell\n```\n\n### Section\n"
        );
    }
}
