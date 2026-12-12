//! Runs an installed build on an installation's game folder, and watches it.

use std::{
    ffi::{OsStr, OsString},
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

/// What a game is started with: the program, its arguments, and the variables of the
/// launcher's environment it must not inherit.
#[derive(Debug, PartialEq)]
pub struct Plan {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub env_removed: Vec<OsString>,
}

/// A variable that would send the game to the wrong folder for its data. Bevy reads the base of
/// its assets from `BEVY_ASSET_ROOT`, then `CARGO_MANIFEST_DIR`, before the binary's folder, so a
/// launcher started with `cargo run` would hand the game the launcher's sources as its data. The
/// other `CARGO*` variables describe the launcher's build, never the game's.
fn leaks_into_the_game(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    name == "CARGO" || name.starts_with("CARGO_") || name == "BEVY_ASSET_ROOT"
}

/// The plan of `bin/rustcraft --game-folder-path <game folder> [--assets-folder-path
/// <install>/data] args... extra...`, `env` being the launcher's variables.
pub fn plan(
    install: &Path,
    game_folder: &Path,
    args: &str,
    extra: &[String],
    env: impl IntoIterator<Item = OsString>,
) -> Plan {
    let mut all: Vec<OsString> = vec!["--game-folder-path".into(), game_folder.into()];
    let data = install.join("data");
    // Said explicitly, so that the game finds its data whatever its environment; a player's own
    // `--assets-folder-path` in the arguments comes after and wins
    if data.is_dir() {
        all.push("--assets-folder-path".into());
        all.push(data.into());
    }
    all.extend(args.split_whitespace().map(OsString::from));
    all.extend(extra.iter().map(OsString::from));
    let mut env_removed: Vec<OsString> = env
        .into_iter()
        .filter(|name| leaks_into_the_game(name))
        .collect();
    env_removed.sort();
    Plan {
        program: paths::game_binary(install),
        args: all,
        env_removed,
    }
}

/// Starts the build in `install` on `game_folder` (see [`plan`]), its output in a log of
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
    let plan = plan(
        install,
        game_folder,
        args,
        extra,
        std::env::vars_os().map(|(name, _)| name),
    );
    let mut command = Command::new(&plan.program);
    command.args(&plan.args);
    for name in &plan.env_removed {
        command.env_remove(name);
    }
    let mut child = command
        .current_dir(install)
        .stdin(Stdio::null())
        .stdout(output.try_clone()?)
        .stderr(output)
        .spawn()
        .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", plan.program.display())))?;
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

/// How long a game that ends by itself counts as one that could not start.
pub const QUICK_EXIT_SECONDS: u64 = 15;

/// Whether an end is a failure the player must see: a code other than 0, or an end within
/// seconds whose log ends on an error. Builds up to 0.27 return 0 when their data cannot be
/// read, after logging the error.
pub fn failed(exit: &Exit, tail: &[String]) -> bool {
    !exit.success
        || (exit.seconds < QUICK_EXIT_SECONDS
            && tail
                .iter()
                .any(|line| line.contains(" ERROR ") || line.contains("panicked")))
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

    fn names(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_cargo_variables_of_the_launcher_never_reach_the_game() {
        let dir = tempfile::tempdir().unwrap();
        let env = names(&[
            "HOME",
            "CARGO",
            "CARGO_MANIFEST_DIR",
            "CARGO_MANIFEST_PATH",
            "CARGO_PKG_NAME",
            "CARGO_PRIMARY_PACKAGE",
            "BEVY_ASSET_ROOT",
            "WAYLAND_DISPLAY",
            "CARGOX",
        ]);
        let plan = plan(dir.path(), dir.path(), "", &[], env);
        for kept in ["HOME", "WAYLAND_DISPLAY", "CARGOX"] {
            assert!(!plan.env_removed.contains(&kept.into()), "{kept}");
        }
        for removed in [
            "CARGO",
            "CARGO_MANIFEST_DIR",
            "CARGO_MANIFEST_PATH",
            "BEVY_ASSET_ROOT",
        ] {
            assert!(plan.env_removed.contains(&removed.into()), "{removed}");
        }
    }

    #[test]
    fn the_game_is_told_where_its_data_is_and_the_player_can_override_it() {
        let dir = tempfile::tempdir().unwrap();
        let (install, folder) = (dir.path().join("versions/x"), dir.path().join("game"));
        let without = plan(&install, &folder, "", &[], []);
        assert!(!without.args.contains(&"--assets-folder-path".into()));

        fs::create_dir_all(install.join("data")).unwrap();
        let args = plan(&install, &folder, "--assets-folder-path /mine", &[], []).args;
        let given: Vec<_> = args
            .iter()
            .enumerate()
            .filter(|(_, a)| *a == "--assets-folder-path")
            .map(|(n, _)| args[n + 1].clone())
            .collect();
        assert_eq!(
            given,
            [install.join("data").into_os_string(), "/mine".into()]
        );
        assert_eq!(args[1], folder.into_os_string());
    }

    #[test]
    fn a_quick_end_on_an_error_is_a_failure_even_with_code_0() {
        let exit = |success, seconds| Exit {
            success,
            code: Some(if success { 0 } else { 1 }),
            log: PathBuf::new(),
            seconds,
        };
        let error = ["2026-12-12T17:48:29Z ERROR client: The content files cannot be read".into()];
        let fine = ["2026-12-12T17:48:29Z  INFO client: bye".to_string()];
        assert!(failed(&exit(true, 0), &error));
        assert!(!failed(&exit(true, 0), &fine));
        assert!(!failed(&exit(true, QUICK_EXIT_SECONDS * 20), &error));
        assert!(failed(&exit(false, QUICK_EXIT_SECONDS * 20), &fine));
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
