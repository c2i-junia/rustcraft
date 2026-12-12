//! Runs an installed build on an installation's game folder, and watches it.

use std::{
    fs,
    io::{self, BufRead, BufReader, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
};

use crate::paths::{self, Layout};

/// The files of the game folder every installation shares when the setting is on: account,
/// keys, video, sound, skin and the list of servers. Worlds stay apart.
pub const SHARED_FILES: [&str; 9] = [
    "account.ron",
    "video.ron",
    "interface.ron",
    "keybindings.ron",
    "audio.ron",
    "player.ron",
    "skin.ron",
    "servers.ron",
    "key_names.ron",
];

/// How a game ended.
#[derive(Clone, Debug)]
pub struct Exit {
    pub success: bool,
    /// The exit code, `None` when a signal killed it.
    pub code: Option<i32>,
    pub log: PathBuf,
    pub seconds: u64,
}

/// A game that runs: `finished` receives its end once.
pub struct Running {
    pub finished: mpsc::Receiver<Exit>,
}

/// Starts `bin/rustcraft -g <game folder>` of the build in `install`, its output in a log of
/// `logs/`. `args` are added, separated by spaces, then `extra`, each one a single argument.
pub fn launch(
    layout: &Layout,
    install: &Path,
    game_folder: &Path,
    installation_id: &str,
    args: &str,
    extra: &[String],
) -> io::Result<Running> {
    fs::create_dir_all(game_folder)?;
    fs::create_dir_all(layout.logs())?;
    prune_logs(&layout.logs(), installation_id, 10);
    let log = layout
        .logs()
        .join(format!("{installation_id}-{}.log", crate::config::now()));
    let output = fs::File::create(&log)?;
    let mut child = Command::new(paths::game_binary(install))
        .arg("--game-folder-path")
        .arg(game_folder)
        .args(args.split_whitespace())
        .args(extra)
        .current_dir(install)
        .stdin(Stdio::null())
        .stdout(output.try_clone()?)
        .stderr(output)
        .spawn()?;
    let (sender, finished) = mpsc::channel();
    let started = std::time::Instant::now();
    let log_path = log;
    thread::spawn(move || {
        let status = child.wait();
        let (success, code) = match status {
            Ok(status) => (status.success(), status.code()),
            Err(_) => (false, None),
        };
        let _ = sender.send(Exit {
            success,
            code,
            log: log_path,
            seconds: started.elapsed().as_secs(),
        });
    });
    Ok(Running { finished })
}

/// Keeps the `keep` newest logs of an installation.
fn prune_logs(logs: &Path, installation_id: &str, keep: usize) {
    let prefix = format!("{installation_id}-");
    let mut found: Vec<PathBuf> = fs::read_dir(logs)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&prefix) && n.ends_with(".log"))
        })
        .collect();
    found.sort();
    let excess = found.len().saturating_sub(keep.saturating_sub(1));
    for old in found.into_iter().take(excess) {
        let _ = fs::remove_file(old);
    }
}

/// The last `lines` lines of a log, read from its end.
pub fn tail(log: &Path, lines: usize) -> Vec<String> {
    let Ok(mut file) = fs::File::open(log) else {
        return Vec::new();
    };
    let length = file.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = file.seek(SeekFrom::Start(length.saturating_sub(256 * 1024)));
    let all: Vec<String> = BufReader::new(file)
        .lines()
        .map_while(Result::ok)
        .map(|line| without_colours(&line))
        .collect();
    all[all.len().saturating_sub(lines)..].to_vec()
}

/// `line` without the ANSI colour codes the game's log writes even into a file.
fn without_colours(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            // ESC [ parameters, up to the letter that ends it
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Before a launch: copies the shared settings into the game folder. The first time, the
/// shared settings are taken from `seed` (the game's default folder), so that a player keeps
/// the settings they had.
pub fn settings_in(shared: &Path, seed: &Path, game_folder: &Path) -> io::Result<()> {
    if !shared.exists() {
        fs::create_dir_all(shared)?;
        copy_settings(seed, shared)?;
    }
    if shared != game_folder {
        fs::create_dir_all(game_folder)?;
        copy_settings(shared, game_folder)?;
    }
    Ok(())
}

/// After a game ended: what it changed in its settings becomes the shared settings.
pub fn settings_out(shared: &Path, game_folder: &Path) -> io::Result<()> {
    fs::create_dir_all(shared)?;
    copy_settings(game_folder, shared)
}

fn copy_settings(from: &Path, to: &Path) -> io::Result<()> {
    for name in SHARED_FILES {
        let source = from.join(name);
        if source.is_file() {
            let target = to.join(name);
            if fs::read(&source).ok() != fs::read(&target).ok() {
                fs::copy(&source, &target)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_settings_are_seeded_then_carried_between_installations() {
        let dir = tempfile::tempdir().unwrap();
        let (shared, default, nightly) = (
            dir.path().join("shared"),
            dir.path().join("rustcraft"),
            dir.path().join("profiles/nightly"),
        );
        fs::create_dir_all(&default).unwrap();
        fs::write(default.join("keybindings.ron"), "jump: Space").unwrap();
        fs::create_dir_all(default.join("saves/home")).unwrap();

        settings_in(&shared, &default, &nightly).unwrap();
        assert_eq!(
            fs::read_to_string(nightly.join("keybindings.ron")).unwrap(),
            "jump: Space"
        );
        assert!(!nightly.join("saves").exists());

        fs::write(nightly.join("keybindings.ron"), "jump: KeyJ").unwrap();
        settings_out(&shared, &nightly).unwrap();
        settings_in(&shared, &default, &default).unwrap();
        assert_eq!(
            fs::read_to_string(default.join("keybindings.ron")).unwrap(),
            "jump: KeyJ"
        );
    }

    #[test]
    fn the_tail_gives_the_last_lines() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("a.log");
        let text: String = (0..500).map(|n| format!("line {n}\n")).collect();
        fs::write(
            &log,
            text + "\u{1b}[2m19:21Z\u{1b}[0m \u{1b}[32m INFO\u{1b}[0m client\n",
        )
        .unwrap();
        assert_eq!(tail(&log, 2), ["line 499", "19:21Z  INFO client"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_game_is_run_on_its_folder_and_its_crash_is_seen() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let install = dir.path().join("versions/x");
        fs::create_dir_all(install.join("bin")).unwrap();
        let binary = paths::game_binary(&install);
        fs::write(&binary, "#!/bin/sh\necho \"folder $2 then $3\"\nexit 3\n").unwrap();
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();
        let layout = Layout::new(dir.path());
        let folder = dir.path().join("game");

        let running = launch(&layout, &install, &folder, "nightly", "--touch", &[]).unwrap();
        let exit = running.finished.recv().unwrap();
        assert!(!exit.success);
        assert_eq!(exit.code, Some(3));
        let last = tail(&exit.log, 1);
        assert_eq!(last, [format!("folder {} then --touch", folder.display())]);
    }
}
