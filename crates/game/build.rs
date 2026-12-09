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
// The dedicated server (`server/src/main.rs`) has no build script: it takes `RUSTCRAFT_COMMIT`
// and `RUSTCRAFT_DIRTY` from the environment of its build (Docker's build arguments), else
// GitHub's `GITHUB_SHA`.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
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
