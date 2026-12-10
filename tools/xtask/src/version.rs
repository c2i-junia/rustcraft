//! `cargo xtask version [--nightly [--date YYYYMMDD]]`: the version of a channel of the game,
//! from the version of its crates, as the game names itself when built with it
//! (`RUSTCRAFT_VERSION`, `crates/game/build.rs`).

use crate::{game_version::Version, release::GAME_CRATES};
use std::{fs, path::Path};

/// What `version` was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub nightly: bool,
    /// The day of the nightly, `YYYYMMDD`; today (UTC) when not given.
    pub date: Option<u32>,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let mut options = Self {
            nightly: false,
            date: None,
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
                other => return Err(format!("unknown argument `{other}`")),
            }
        }
        if options.date.is_some() && !options.nightly {
            return Err("--date names the day of a nightly: add --nightly".into());
        }
        Ok(options)
    }
}

/// The version the crates of the game carry: the three must agree, as the release workflow
/// checks against the tag.
pub fn crates_version(root: &Path) -> Result<Version, String> {
    let mut found: Option<(Version, &str)> = None;
    for name in GAME_CRATES {
        let path = root.join(name).join("Cargo.toml");
        let manifest =
            fs::read_to_string(&path).map_err(|err| format!("{}: {err}", path.display()))?;
        let text = crate::game_version::package_version(&manifest)
            .ok_or_else(|| format!("{}: no version in [package]", path.display()))?;
        let version = Version::parse(text)
            .filter(|version| version.nightly.is_none())
            .ok_or_else(|| format!("{}: `{text}` is not x.y.z", path.display()))?;
        match found {
            Some((first, first_name)) if first != version => {
                return Err(format!(
                    "the crates of the game disagree: {first_name} is {first}, {name} is {version}"
                ))
            }
            Some(_) => {}
            None => found = Some((version, name)),
        }
    }
    found
        .map(|(version, _)| version)
        .ok_or_else(|| "no crate of the game".into())
}

/// The version of the channel asked, in full: `0.26.0`, `0.27.0-nightly.20261210`.
pub fn version(root: &Path, options: &Options) -> Result<Version, String> {
    let stable = crates_version(root)?;
    Ok(if options.nightly {
        stable.nightly_after(options.date.unwrap_or_else(crate::game_version::today))
    } else {
        stable
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    fn checkout(versions: [&str; 3]) -> Scratch {
        let scratch = Scratch::new();
        for (name, version) in GAME_CRATES.iter().zip(versions) {
            scratch.write(
                &format!("{name}/Cargo.toml"),
                &format!("[package]\nname = \"{name}\"\nversion = \"{version}\"\n"),
            );
        }
        scratch
    }

    #[test]
    fn the_nightly_is_the_next_version_on_its_day_and_comes_after_the_stable() {
        let scratch = checkout(["0.26.0"; 3]);
        let stable = version(scratch.root(), &Options::parse(&[]).unwrap()).unwrap();
        let options = Options::parse(&args(&["--nightly", "--date", "20261210"])).unwrap();
        let nightly = version(scratch.root(), &options).unwrap();
        assert_eq!(stable.to_string(), "0.26.0");
        assert!(stable < nightly && nightly < Version::new(0, 27, 0));
        assert_eq!(nightly.release(), Version::new(0, 27, 0));
        assert_eq!(nightly.nightly, Some(20261210));
    }

    #[test]
    fn crates_that_disagree_are_named() {
        let scratch = checkout(["0.26.0", "0.26.0", "0.25.0"]);
        let error = crates_version(scratch.root()).unwrap_err();
        assert!(
            error.contains("shared") && error.contains("0.25.0"),
            "{error}"
        );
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
