// Embeds the commit the game is built from, which `main` hands to the client and the server it
// embeds (`client::set_build`, `server::set_build`) for the main menu, the performance report
// and telemetry: `RUSTCRAFT_COMMIT` (its short hash of 7 characters, as GitHub shows it, `unknown` without git), `RUSTCRAFT_DIRTY`
// (`1` when tracked files differed from it when this ran, else `0`) and `RUSTCRAFT_BRANCH` (the
// branch checked out; on a detached HEAD the tag it is on, else `detached`; `unknown` without
// git). Variables of the same names in the environment win, for CI builds; in GitHub Actions,
// whose checkout is detached, the branch comes from `GITHUB_HEAD_REF` (a pull request) or
// `GITHUB_REF_NAME`.
//
// It is here, in the few lines of the game's binary, and not in `client` or `server`: when it
// runs again only this package is rebuilt (and the binary relinked), never those libraries.
//
// It runs again only when HEAD or the branch HEAD points to change (a commit, a checkout, a
// reset), not when the index does, so that `git status` or `git add` rebuild nothing: the dirty
// flag says what the tree was at the last of those, and an edit made since does not change it.
//
// A dev build (the `dev` and `test` profiles) does not watch git at all and its commit and branch
// are `dev`: otherwise each commit or checkout would rerun this, change the value and relink the
// game for a hash nobody reads in dev. `play`, release and CI builds still embed the hash and
// the branch.
//
// It also names the build (`src/version.rs`): `RUSTCRAFT_VERSION`, the version the game shows, and
// `RUSTCRAFT_CHANNEL`, from the environment variables of the same names:
//
// - `RUSTCRAFT_CHANNEL=nightly`: the next version and the day (`0.27.0-nightly.20261210`), the day
//   from `RUSTCRAFT_NIGHTLY_DATE` (`YYYYMMDD`), else today in UTC;
// - `RUSTCRAFT_CHANNEL=stable`, or a build that is not `dev`: the version of the crates (`0.26.0`);
// - a dev build: the version of the crates too, its channel `dev`;
// - `RUSTCRAFT_VERSION` given (what `cargo xtask version --nightly` prints, so that every job of
//   a nightly names it alike) wins over both, and a nightly version makes the channel `nightly`.
//
// And it writes the notes of that version to `$OUT_DIR/release-notes.md`, which `main` embeds for
// the About tab of the settings: the page `docs/releases/<version>.md` (or `archive/`) of a stable
// build, the fragments of `changelog.d/` for a nightly, nothing for a dev build.
//
// The dedicated server (`server/src/main.rs`) has no build script: it takes `RUSTCRAFT_COMMIT`
// and `RUSTCRAFT_DIRTY` from the environment of its build (Docker's build arguments), else
// GitHub's `GITHUB_SHA`.

use std::path::{Path, PathBuf};
use std::process::Command;

#[allow(dead_code)]
#[path = "src/version.rs"]
mod version;

use version::{Channel, Version};

fn main() {
    name_the_build();
    println!("cargo:rerun-if-env-changed=RUSTCRAFT_COMMIT");
    println!("cargo:rerun-if-env-changed=RUSTCRAFT_DIRTY");
    println!("cargo:rerun-if-env-changed=RUSTCRAFT_BRANCH");
    println!("cargo:rerun-if-env-changed=GITHUB_HEAD_REF");
    println!("cargo:rerun-if-env-changed=GITHUB_REF_NAME");
    if std::env::var("PROFILE").as_deref() == Ok("debug") && from_env("RUSTCRAFT_COMMIT").is_none()
    {
        println!("cargo:rerun-if-changed=build.rs");
        println!("cargo:rustc-env=RUSTCRAFT_COMMIT=dev");
        println!("cargo:rustc-env=RUSTCRAFT_DIRTY=0");
        let branch = from_env("RUSTCRAFT_BRANCH").unwrap_or_else(|| "dev".into());
        println!("cargo:rustc-env=RUSTCRAFT_BRANCH={branch}");
        return;
    }
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo"));
    match git_dir(&manifest) {
        Some(git_dir) => watch(&git_dir),
        // without it, cargo would run this again at any change of the package
        None => println!("cargo:rerun-if-changed=build.rs"),
    }
    let commit = from_env("RUSTCRAFT_COMMIT")
        .or_else(|| git(&manifest, &["rev-parse", "--short=7", "HEAD"]).filter(|c| !c.is_empty()))
        .unwrap_or_else(|| "unknown".into());
    let dirty = from_env("RUSTCRAFT_DIRTY").unwrap_or_else(|| {
        // no optional locks: `status` does not rewrite the index while git runs beside
        let status = git(
            &manifest,
            &[
                "--no-optional-locks",
                "status",
                "--porcelain",
                "--untracked-files=no",
            ],
        );
        if status.is_some_and(|s| !s.is_empty()) {
            "1".into()
        } else {
            "0".into()
        }
    });
    let branch = from_env("RUSTCRAFT_BRANCH")
        .or_else(|| from_env("GITHUB_HEAD_REF"))
        .or_else(|| from_env("GITHUB_REF_NAME"))
        .or_else(|| branch(&manifest))
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=RUSTCRAFT_COMMIT={commit}");
    println!("cargo:rustc-env=RUSTCRAFT_DIRTY={dirty}");
    println!("cargo:rustc-env=RUSTCRAFT_BRANCH={branch}");
}

/// The branch checked out in the checkout holding `dir`; on a detached HEAD (a release built from
/// a tag) the tag HEAD is on, else `detached`. `None` without git.
fn branch(dir: &Path) -> Option<String> {
    let head = git(dir, &["rev-parse", "--abbrev-ref", "HEAD"]).filter(|b| !b.is_empty())?;
    if head != "HEAD" {
        return Some(head);
    }
    Some(
        git(dir, &["describe", "--tags", "--exact-match", "HEAD"])
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "detached".into()),
    )
}

fn from_env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

/// What git writes, trimmed, when it succeeds.
fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// The git folder of the checkout holding `dir`. In a worktree `.git` is a file that names it.
fn git_dir(dir: &Path) -> Option<PathBuf> {
    let dot_git = dir
        .ancestors()
        .map(|d| d.join(".git"))
        .find(|p| p.exists())?;
    if dot_git.is_dir() {
        return Some(dot_git);
    }
    let text = std::fs::read_to_string(&dot_git).ok()?;
    let target = text.trim().strip_prefix("gitdir:")?.trim();
    Some(dot_git.parent()?.join(target))
}

/// Runs this again when HEAD moves: HEAD and its log, the branch it names, the packed refs. Not
/// the index, which `git status` and `git add` rewrite.
fn watch(git_dir: &Path) {
    // a worktree keeps its refs in the main checkout's git folder
    let common = std::fs::read_to_string(git_dir.join("commondir"))
        .map(|c| git_dir.join(c.trim()))
        .unwrap_or_else(|_| git_dir.to_path_buf());
    // HEAD's log grows at each commit, checkout or reset, even when the branch is packed
    let mut files = vec![
        git_dir.join("HEAD"),
        git_dir.join("logs").join("HEAD"),
        common.join("packed-refs"),
    ];
    if let Ok(head) = std::fs::read_to_string(git_dir.join("HEAD")) {
        if let Some(reference) = head.trim().strip_prefix("ref:") {
            files.push(common.join(reference.trim()));
        }
    }
    // a file that does not exist would make cargo run this at every build
    for file in files.into_iter().filter(|f| f.exists()) {
        println!("cargo:rerun-if-changed={}", file.display());
    }
}

/// `RUSTCRAFT_VERSION`, `RUSTCRAFT_CHANNEL` and the notes of the version (see the top of this
/// file).
fn name_the_build() {
    println!("cargo:rerun-if-changed=src/version.rs");
    println!("cargo:rerun-if-env-changed=RUSTCRAFT_VERSION");
    println!("cargo:rerun-if-env-changed=RUSTCRAFT_CHANNEL");
    println!("cargo:rerun-if-env-changed=RUSTCRAFT_NIGHTLY_DATE");
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let root = manifest
        .ancestors()
        .nth(2)
        .expect("crates/game is two folders under the root");
    // the version of the game is the client's, which `cargo xtask release` sets
    let client = root.join("client").join("Cargo.toml");
    println!("cargo:rerun-if-changed={}", client.display());
    let crates = std::fs::read_to_string(&client)
        .ok()
        .and_then(|text| version::package_version(&text).and_then(Version::parse))
        .unwrap_or_else(|| panic!("{}: no version x.y.z in [package]", client.display()));
    let asked = from_env("RUSTCRAFT_CHANNEL").map(|name| {
        Channel::parse(&name)
            .unwrap_or_else(|| panic!("RUSTCRAFT_CHANNEL={name}: dev, nightly or stable"))
    });
    let dev_profile = std::env::var("PROFILE").as_deref() == Ok("debug");
    let (version, channel) = match from_env("RUSTCRAFT_VERSION") {
        Some(text) => {
            let version = Version::parse(&text)
                .unwrap_or_else(|| panic!("RUSTCRAFT_VERSION={text}: not a version"));
            let channel = if version.nightly.is_some() {
                Channel::Nightly
            } else {
                asked.unwrap_or(Channel::Stable)
            };
            (version, channel)
        }
        None => match asked.unwrap_or(if dev_profile {
            Channel::Dev
        } else {
            Channel::Stable
        }) {
            Channel::Nightly => {
                let day = from_env("RUSTCRAFT_NIGHTLY_DATE").map_or_else(version::today, |day| {
                    version::parse_day(&day)
                        .unwrap_or_else(|| panic!("RUSTCRAFT_NIGHTLY_DATE={day}: not YYYYMMDD"))
                });
                (crates.nightly_after(day), Channel::Nightly)
            }
            channel => (crates, channel),
        },
    };
    println!("cargo:rustc-env=RUSTCRAFT_VERSION={version}");
    println!("cargo:rustc-env=RUSTCRAFT_CHANNEL={}", channel.name());
    let notes = match channel {
        // nothing to read again at each edit of the docs while iterating
        Channel::Dev => String::new(),
        Channel::Nightly => {
            let folder = root.join("changelog.d");
            // a folder: Cargo runs this again when a file is added to it, removed or edited
            println!("cargo:rerun-if-changed={}", folder.display());
            let fragments: Vec<(String, String)> = std::fs::read_dir(&folder)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|entry| {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let text = std::fs::read_to_string(entry.path()).ok()?;
                    Some((name, text))
                })
                .collect();
            version::fragments_page(&fragments)
        }
        Channel::Stable => {
            let releases = root.join("docs").join("releases");
            println!("cargo:rerun-if-changed={}", releases.display());
            version
                .page()
                .and_then(|page| {
                    [
                        releases.join(format!("{page}.md")),
                        releases.join("archive").join(format!("{page}.md")),
                    ]
                    .into_iter()
                    .find_map(|path| std::fs::read_to_string(path).ok())
                })
                .unwrap_or_default()
        }
    };
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("set by cargo"));
    std::fs::write(out.join("release-notes.md"), notes).expect("write the notes of the version");
}
