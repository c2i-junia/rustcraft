//! `cargo xtask <task>`: the tasks of the repository that need logic (the `Justfile` keeps the
//! aliases). Standard library only.

mod aur;
mod cli;
mod docs;
mod fragments;
mod notes;
mod protocol;
mod release;
mod size;
mod version;
mod wit;

// the same file the build script of `crates/protocol` compiles: one definition of the number
#[allow(dead_code)]
#[path = "../../../crates/protocol/src/version.rs"]
mod protocol_version;

// the same file the build script of the game names its build with: one definition of a version
#[allow(dead_code)]
#[path = "../../../crates/game/src/version.rs"]
mod game_version;

use std::{
    env,
    path::{Path, PathBuf},
    process::ExitCode,
};

const HELP: &str = "\
cargo xtask <task>

Tasks:
  changelog [--check | --regenerate]
      Checks the fragments of changelog.d/ (header, kind, area, text) and prints what the
      next version's page would say. --check prints nothing but the errors. --regenerate
      writes CHANGELOG.md and docs/releases/README.md again from the pages of the versions
      (after a page was corrected by hand), and releases nothing.

  release <version> [--date YYYY-MM-DD] [--summary <text>]
      Assembles the fragments into a version, in the working tree only:
        1. writes docs/releases/<version>.md, grouped by kind then area;
        2. regenerates CHANGELOG.md (the last 5 versions), docs/releases/README.md and
           docs/reference/protocol.md;
        3. sets the version of the workspace (Cargo.toml and Cargo.lock);
        4. removes the fragments it used.
      It creates no commit, no tag and no pull request: look at the diff, commit it as
      `release: <version>`, then tag. <version> is x.y or x.y.z; x.y.0 is written x.y.

  protocol [--check | --print]
      Regenerates docs/reference/protocol.md from crates/protocol/changes/. --check fails
      when the page is not up to date, and writes nothing. --print writes nothing and prints
      the PROTOCOL_ID and the PROTOCOL_HASH the build counts from that folder (`151
      0x0123456789abcdef`): what the browser game's version.json tells (.github/workflows/web.yml).

  version [--nightly [--date YYYYMMDD] | --tag <tag>]
      Prints the version of a channel, from the version of the workspace: x.y.z for a
      stable release, x.(y+1).0-nightly.YYYYMMDD for the nightly of that day (today, UTC,
      without --date). A build given it in RUSTCRAFT_VERSION shows it (crates/game/build.rs).
      --tag fails unless <tag> names this version (v0.27, v0.27.1) and it has its page.

  notes [<version>]
      Prints the notes of a GitHub release, cut to what GitHub takes: the page of a version
      released, or, without a version, the newest fragments of changelog.d/ (the nightly).

  aur <version> [--sums <SHA256SUMS.txt>] [--source <tag.tar.gz>] [--pkgrel <n>]
      Sets the version, the tag and the checksums of the AUR packages (deploy/aur/) and
      writes their .SRCINFO: rustcraft-bin takes the sum of the Linux archive from the
      release's SHA256SUMS.txt, rustcraft the sum of the archive of the tag's sources. A sum
      not given is SKIP. It publishes nothing.

  docs [--check]
      Writes the generated pages of docs/reference/: cli.md (the options of the game and of
      the server, from their clap Args), modapi.md (from crates/modapi/wit/modapi.wit) and
      commands.md (through a test of the server, which builds the server's tests). --check
      fails when cli.md or modapi.md differs from the code, and writes nothing; commands.md
      is checked by that test of the server.

  size
      Lists the source files over 1500 lines, the longest first. Blocks nothing.

  help
      This text.
";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&repository(), &args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

/// The root of the repository: two folders above this crate.
fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("tools/xtask is two folders under the root")
        .to_path_buf()
}

fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let (task, rest) = match args.split_first() {
        Some((task, rest)) => (task.as_str(), rest),
        None => ("help", &[][..]),
    };
    match task {
        "changelog" => {
            let flag = match rest {
                [] => None,
                [flag] if ["--check", "--regenerate"].contains(&flag.as_str()) => {
                    Some(flag.as_str())
                }
                _ => {
                    return Err(format!(
                        "expected nothing, --check or --regenerate, got: {}",
                        rest.join(" ")
                    ))
                }
            };
            let fragments = fragments::read_all(root)?;
            match flag {
                Some("--check") => {}
                Some(_) => {
                    release::write_changelog(root)?;
                    println!("wrote CHANGELOG.md and {}/README.md", release::RELEASES);
                }
                None => print!(
                    "{}",
                    release::preview(&fragments, protocol::version(root)?.id)
                ),
            }
            Ok(())
        }
        "release" => {
            let options = release::Options::parse(rest)?;
            let done = release::release(root, &options)?;
            println!("{done}");
            Ok(())
        }
        "protocol" => match rest {
            [flag] if flag == "--print" => {
                let version = protocol::version(root)?;
                println!("{} {:#018x}", version.id, version.hash);
                Ok(())
            }
            _ => {
                let check = only_flag(rest, "--check")?;
                protocol::write_page(root, check).map(|message| println!("{message}"))
            }
        },
        "version" => {
            let options = version::Options::parse(rest)?;
            println!("{}", version::version(root, &options)?);
            Ok(())
        }
        "notes" => notes::notes(root, rest).map(|notes| print!("{notes}")),
        "aur" => {
            let options = aur::Options::parse(rest)?;
            println!("{}", aur::update(root, &options)?);
            Ok(())
        }
        "docs" => {
            let check = only_flag(rest, "--check")?;
            docs::run(root, check).map(|message| println!("{message}"))
        }
        "size" => {
            if !rest.is_empty() {
                return Err(format!("expected nothing, got: {}", rest.join(" ")));
            }
            size::report(root).map(|report| print!("{report}"))
        }
        "help" | "--help" | "-h" => {
            print!("{HELP}");
            Ok(())
        }
        other => Err(format!("unknown task `{other}`\n\n{HELP}")),
    }
}

/// Whether `args` is the single flag `flag`; nothing else is taken.
fn only_flag(args: &[String], flag: &str) -> Result<bool, String> {
    match args {
        [] => Ok(false),
        [one] if one == flag => Ok(true),
        _ => Err(format!(
            "expected nothing or {flag}, got: {}",
            args.join(" ")
        )),
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::atomic::{AtomicU32, Ordering},
    };

    /// A folder of its own under the temporary folder of the system, removed when dropped.
    pub struct Scratch(pub PathBuf);

    impl Scratch {
        pub fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let path = std::env::temp_dir().join(format!(
                "rustcraft-xtask-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        /// Writes `text` to the file `relative` of the folder, with its parents.
        pub fn write(&self, relative: &str, text: &str) {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }

        pub fn read(&self, relative: &str) -> String {
            fs::read_to_string(self.0.join(relative))
                .unwrap_or_else(|err| panic!("{relative}: {err}"))
        }

        pub fn exists(&self, relative: &str) -> bool {
            self.0.join(relative).exists()
        }

        pub fn root(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    #[test]
    fn an_unknown_task_or_a_stray_argument_is_refused_with_the_reason() {
        let scratch = testing::Scratch::new();

        let unknown = run(scratch.root(), &args(&["relase"])).unwrap_err();
        assert!(unknown.contains("relase"), "{unknown}");
        let stray = run(scratch.root(), &args(&["protocol", "--chek"])).unwrap_err();
        assert!(stray.contains("--chek"), "{stray}");
    }

    #[test]
    fn the_help_says_that_a_release_creates_no_tag_and_no_pull_request() {
        // the promise of the task: whoever runs it must read it before running it
        assert!(HELP.contains("no tag"));
        assert!(HELP.contains("no pull request"));
    }
}
