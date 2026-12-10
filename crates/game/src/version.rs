//! The named versions of the game and its channels, with the standard library only: the build
//! script of the game (`build.rs`) names the build with it, and `cargo xtask version` prints the
//! same name (`tools/xtask` includes this file, which is where its tests run).
//!
//! - `stable`: `x.y.z`, the version of the workspace (`[workspace.package]` of `Cargo.toml`), as a
//!   tag `vx.y` releases it (`x.y.0` is written `x.y` by the tags and the pages of the versions);
//! - `nightly`: `x.(y+1).0-nightly.YYYYMMDD`, the next version and the day it was built: after
//!   the stable release before it, before the stable release it leads to;
//! - `dev`: a build of a checkout, named as stable, which says `dev` beside its version.

use std::{cmp::Ordering, fmt};

/// Where a build of the game is published.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    /// A build of a checkout: `cargo run`, `just play`.
    Dev,
    /// Built each night from `main`.
    Nightly,
    /// A tagged release.
    Stable,
}

impl Channel {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim() {
            "dev" => Some(Self::Dev),
            "nightly" => Some(Self::Nightly),
            "stable" => Some(Self::Stable),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Dev => "dev",
            Self::Nightly => "nightly",
            Self::Stable => "stable",
        }
    }
}

/// A version of the game: `x.y.z`, or `x.y.z-nightly.YYYYMMDD`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
    /// The day of a nightly, `YYYYMMDD`; none for a release.
    pub nightly: Option<u32>,
}

impl Version {
    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
            nightly: None,
        }
    }

    /// `0.26`, `0.26.1`, `0.26.0` or `0.27.0-nightly.20261210`, with or without a leading `v`.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let text = text.strip_prefix('v').unwrap_or(text);
        let (release, nightly) = match text.split_once('-') {
            Some((release, pre)) => {
                let day = pre.strip_prefix("nightly.")?;
                (release, Some(parse_day(day)?))
            }
            None => (text, None),
        };
        let mut numbers = release.split('.').map(number);
        let major = numbers.next()??;
        let minor = numbers.next()??;
        let patch = match numbers.next() {
            Some(patch) => patch?,
            // a nightly is always written in full
            None if nightly.is_some() => return None,
            None => 0,
        };
        if numbers.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
            nightly,
        })
    }

    /// The nightly built on `day` (`YYYYMMDD`) after this release: the next minor version.
    pub fn nightly_after(self, day: u32) -> Self {
        Self {
            major: self.major,
            minor: self.minor + 1,
            patch: 0,
            nightly: Some(day),
        }
    }

    /// The release this version is or leads to, without its day.
    pub fn release(self) -> Self {
        Self {
            nightly: None,
            ..self
        }
    }

    /// The name of its page in `docs/releases/` (without `.md`), as the tags name it: `0.26`,
    /// `0.26.1`. A nightly has none.
    pub fn page(self) -> Option<String> {
        if self.nightly.is_some() {
            return None;
        }
        Some(match self.patch {
            0 => format!("{}.{}", self.major, self.minor),
            patch => format!("{}.{}.{patch}", self.major, self.minor),
        })
    }
}

/// Releases in order; a nightly comes after the release before it and before the release it
/// leads to, and two nightlies of one version in the order of their days.
impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.nightly, other.nightly) {
                (None, None) => Ordering::Equal,
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (Some(a), Some(b)) => a.cmp(&b),
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// In full: `0.26.0`, `0.27.0-nightly.20261210`.
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if let Some(day) = self.nightly {
            write!(f, "-nightly.{day:08}")?;
        }
        Ok(())
    }
}

fn number(part: &str) -> Option<u32> {
    if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    part.parse().ok()
}

/// A day written `YYYYMMDD`, with a month and a day of the month that exist.
pub fn parse_day(text: &str) -> Option<u32> {
    if text.len() != 8 {
        return None;
    }
    let day = number(text)?;
    let (month, of_month) = (day / 100 % 100, day % 100);
    ((1..=12).contains(&month) && (1..=31).contains(&of_month)).then_some(day)
}

/// The day (`YYYYMMDD`) of a count of days since 1970-01-01 (the civil calendar of Howard
/// Hinnant).
pub fn day_of_days(days: i64) -> u32 {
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
    (year * 10_000 + month * 100 + day) as u32
}

/// Today in UTC, `YYYYMMDD`.
pub fn today() -> u32 {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    day_of_days((seconds / 86_400) as i64)
}

/// The `version = "…"` of the `[workspace.package]` table of the root's manifest: the version of
/// the game.
pub fn workspace_version(manifest: &str) -> Option<&str> {
    let mut inside = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == "[workspace.package]";
            continue;
        }
        if !inside {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            if key.trim() == "version" {
                return value.trim().strip_prefix('"')?.split('"').next();
            }
        }
    }
    None
}

/// The changes a nightly brings, from the fragments of `changelog.d/` as `(file name, text)`:
/// a Markdown list, one item per fragment without its header, the newest file first. Nothing
/// when there is no fragment.
pub fn fragments_page(fragments: &[(String, String)]) -> String {
    let mut sorted: Vec<&(String, String)> = fragments
        .iter()
        .filter(|(name, _)| name.ends_with(".md") && name != "README.md")
        .collect();
    sorted.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out = String::new();
    for (_, source) in sorted {
        let text = fragment_text(source);
        if !text.is_empty() {
            out.push_str(&format!("- {text}\n"));
        }
    }
    out
}

/// The text of a fragment, without its header between two `---`, on one line.
fn fragment_text(source: &str) -> String {
    let mut lines = source.lines();
    let body: Vec<&str> = if source.trim_start().starts_with("---") {
        let mut lines = lines.by_ref().skip_while(|line| line.trim() != "---");
        lines.next();
        lines
            .skip_while(|line| line.trim() != "---")
            .skip(1)
            .collect()
    } else {
        lines.collect()
    };
    body.iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap_or_else(|| panic!("{text} is a version"))
    }

    #[test]
    fn a_nightly_comes_after_the_stable_before_it_and_before_the_stable_it_leads_to() {
        let stable = v("0.26");
        let nightly = stable.nightly_after(20261210);
        assert!(stable < nightly);
        assert!(nightly < v("0.27"));
        assert!(nightly < v("0.27.1"));
        assert!(v("0.26.1") < nightly);
        assert_eq!(nightly.release(), v("0.27.0"));
    }

    #[test]
    fn nightlies_of_one_version_follow_their_days() {
        let base = v("0.26");
        assert!(base.nightly_after(20261210) < base.nightly_after(20261211));
        assert!(base.nightly_after(20261231) < base.nightly_after(20270101));
    }

    #[test]
    fn releases_compare_by_number_not_by_text() {
        assert!(v("0.9") < v("0.10"));
        assert!(v("0.26.9") < v("0.26.10"));
        assert!(v("1.0") > v("0.99.99"));
        assert_eq!(v("0.26"), v("0.26.0"));
    }

    #[test]
    fn a_version_reads_back_what_it_writes() {
        for text in ["0.26.0", "0.26.1", "1.2.3", "0.27.0-nightly.20261210"] {
            assert_eq!(v(text).to_string(), text);
        }
        assert_eq!(v("v0.26").to_string(), "0.26.0");
    }

    #[test]
    fn what_is_not_a_version_is_refused() {
        for text in [
            "",
            "0",
            "0.26.0.1",
            "0.x",
            "0.26-rc.1",
            "0.27.0-nightly",
            "0.27.0-nightly.2026121",
            "0.27.0-nightly.20261310",
            "0.27-nightly.20261210",
            "-1.0",
        ] {
            assert_eq!(Version::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn the_page_of_a_release_is_named_as_its_tag_and_a_nightly_has_none() {
        assert_eq!(v("0.26.0").page().as_deref(), Some("0.26"));
        assert_eq!(v("0.26.2").page().as_deref(), Some("0.26.2"));
        assert_eq!(v("0.27.0-nightly.20261210").page(), None);
    }

    #[test]
    fn the_days_of_the_calendar_are_counted_from_1970() {
        assert_eq!(day_of_days(0), 19700101);
        // a leap day, and the day after it
        assert_eq!(day_of_days(19_782), 20240229);
        assert_eq!(day_of_days(19_783), 20240301);
        assert!(parse_day(&today().to_string()).is_some());
    }

    #[test]
    fn the_version_of_the_game_is_the_one_of_the_workspace() {
        let manifest = "[package]\nversion = \"9.9.9\"\n\n[workspace.package]\nedition = \"2021\"\n\
                        version = \"0.26.0\" # the game\n\n[workspace.dependencies]\nversion = \"1\"\n";
        assert_eq!(workspace_version(manifest), Some("0.26.0"));
        assert_eq!(workspace_version("[package]\nversion = \"1.0.0\"\n"), None);
    }

    #[test]
    fn the_page_of_a_nightly_lists_each_fragment_without_its_header() {
        let fragments = [
            (
                "2026-12-09-older.md".to_string(),
                "---\nkind: fix\narea: ui\n---\nThe older\nchange.\n".to_string(),
            ),
            (
                "2026-12-10-newer.md".to_string(),
                "---\nkind: feature\narea: game\n---\n\nThe newer change.\n".to_string(),
            ),
            (
                "README.md".to_string(),
                "# Changelog fragments\n".to_string(),
            ),
        ];
        let page = fragments_page(&fragments);
        let items: Vec<&str> = page.lines().collect();
        assert_eq!(items, ["- The newer change.", "- The older change."]);
        assert!(!page.contains("kind:"));
        assert_eq!(fragments_page(&[]), "");
    }
}
