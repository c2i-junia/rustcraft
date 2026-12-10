//! `cargo xtask version [--nightly [--date YYYYMMDD] | --tag <tag>]`: the version of a channel of
//! the game, from the version of the workspace, as the game names itself when built with it
//! (`RUSTCRAFT_VERSION`, `crates/game/build.rs`). With a tag, it checks that the checkout is the
//! release this tag names, as `release.yml` does before it builds anything.

use crate::{
    game_version::{workspace_version, Version},
    release,
};
use std::{fs, path::Path};

/// What `version` was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub nightly: bool,
    /// The day of the nightly, `YYYYMMDD`; today (UTC) when not given.
    pub date: Option<u32>,
    /// The tag of a release, which must be the one of this checkout.
    pub tag: Option<String>,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let mut options = Self {
            nightly: false,
            date: None,
            tag: None,
        };
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--nightly" => options.nightly = true,
                "--date" => {
                    let day = args.next().ok_or("--date takes a value: YYYYMMDD")?;
                    let day = day.replace('-', "");
                    options.date = Some(
                        crate::game_version::parse_day(&day)
                            .ok_or_else(|| format!("--date `{day}` is not YYYYMMDD"))?,
                    );
                }
                "--tag" => {
                    let tag = args.next().ok_or("--tag takes a value: v0.27")?;
                    options.tag = Some(tag.clone());
                }
                other => return Err(format!("unknown argument `{other}`")),
            }
        }
        if options.date.is_some() && !options.nightly {
            return Err("--date names the day of a nightly: add --nightly".into());
        }
        if options.tag.is_some() && options.nightly {
            return Err("--tag names a stable release, not a nightly".into());
        }
        Ok(options)
    }
}

/// The version of the game, `x.y.z`: `[workspace.package]` of the root's manifest.
pub fn stable(root: &Path) -> Result<Version, String> {
    let path = root.join("Cargo.toml");
    let manifest = fs::read_to_string(&path).map_err(|err| format!("{}: {err}", path.display()))?;
    let text = workspace_version(&manifest)
        .ok_or_else(|| format!("{}: no version in [workspace.package]", path.display()))?;
    Version::parse(text)
        .filter(|version| version.nightly.is_none())
        .ok_or_else(|| format!("{}: `{text}` is not x.y.z", path.display()))
}

/// The version of the channel asked, in full: `0.26.0`, `0.27.0-nightly.20261210`.
pub fn version(root: &Path, options: &Options) -> Result<Version, String> {
    let stable = stable(root)?;
    if let Some(tag) = &options.tag {
        check_tag(root, stable, tag)?;
    }
    Ok(if options.nightly {
        stable.nightly_after(options.date.unwrap_or_else(crate::game_version::today))
    } else {
        stable
    })
}

/// Refuses `tag` unless it is the one of `version`, written as the archives and the pages name
/// it (`v0.27`, never `v0.27.0`), and this version has its page.
fn check_tag(root: &Path, version: Version, tag: &str) -> Result<(), String> {
    let page = version.page().expect("a release");
    let wanted = format!("v{page}");
    if tag != wanted {
        return Err(format!(
            "the tag {tag} is not the version of Cargo.toml: {version} is tagged {wanted}"
        ));
    }
    let page = format!("{page}.md");
    let path = root.join(release::RELEASES).join(&page);
    if !path.is_file() {
        return Err(format!(
            "{}/{page} does not exist: run `cargo xtask release {version}` and tag its commit",
            release::RELEASES
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    fn checkout(version: &str) -> Scratch {
        let scratch = Scratch::new();
        scratch.write(
            "Cargo.toml",
            &format!("[workspace]\nmembers = []\n\n[workspace.package]\nversion = \"{version}\"\n"),
        );
        scratch
    }

    #[test]
    fn the_nightly_is_the_next_version_on_its_day_and_comes_after_the_stable() {
        let scratch = checkout("0.26.0");
        let stable = version(scratch.root(), &Options::parse(&[]).unwrap()).unwrap();
        let options = Options::parse(&args(&["--nightly", "--date", "20261210"])).unwrap();
        let nightly = version(scratch.root(), &options).unwrap();
        assert_eq!(stable.to_string(), "0.26.0");
        assert!(stable < nightly && nightly < Version::new(0, 27, 0));
        assert_eq!(nightly.release(), Version::new(0, 27, 0));
        assert_eq!(nightly.nightly, Some(20261210));
    }

    #[test]
    fn a_tag_is_taken_only_when_it_names_the_version_and_the_version_has_its_page() {
        let scratch = checkout("0.27.0");
        let tagged = |tag: &str| {
            let options = Options::parse(&args(&["--tag", tag])).unwrap();
            version(scratch.root(), &options)
        };

        let no_page = tagged("v0.27").unwrap_err();
        assert!(no_page.contains("cargo xtask release"), "{no_page}");
        scratch.write("docs/releases/0.27.md", "# Rustcraft 0.27\n");
        assert_eq!(tagged("v0.27").unwrap(), Version::new(0, 27, 0));
        // `v0.27.0` would name archives named otherwise than the page
        for tag in ["v0.27.0", "v0.26", "0.27", "v0.27.1", "v0.27.0-rc.1"] {
            let error = tagged(tag).unwrap_err();
            assert!(error.contains("v0.27"), "{error}");
        }
        assert!(Options::parse(&args(&["--nightly", "--tag", "v0.27"])).is_err());
    }

    #[test]
    fn a_date_without_nightly_or_a_wrong_date_is_refused() {
        assert!(Options::parse(&args(&["--date", "20261210"])).is_err());
        assert!(Options::parse(&args(&["--nightly", "--date", "2026-13-01"])).is_err());
        assert!(Options::parse(&args(&["--nightly", "--date"])).is_err());
        assert!(Options::parse(&args(&["--stable"])).is_err());
        let dashed = Options::parse(&args(&["--nightly", "--date", "2026-12-10"])).unwrap();
        assert_eq!(dashed.date, Some(20261210));
    }
}
