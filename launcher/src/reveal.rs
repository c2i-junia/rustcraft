//! Opens a folder or a file in the player's own application.
//!
//! `open::that` hands the path to `xdg-open`, which on a desktop it does not know (sway, i3...)
//! runs the default application's `Exec` as it is, even when its `.desktop` says
//! `Terminal=true`: a file manager of the terminal, such as yazi or ranger, then starts with no
//! terminal and quits at once, and nothing opens. Such an application is run here in a terminal.
//! URLs still go through `open::that`.

use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// Opens `path` (a folder or a file) without waiting for the application.
pub fn reveal(path: &Path) -> io::Result<()> {
    match command_for(path) {
        Some(command) => spawn_detached(&command),
        None => open::that_detached(path),
    }
}

/// The command [`reveal`] runs for `path` itself, `None` when it leaves it to `open`: for the
/// report of a test, or to see what a machine would do.
pub fn command_for(path: &Path) -> Option<Vec<OsString>> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let mime = if path.is_dir() {
        "inode/directory".to_string()
    } else {
        output(
            "xdg-mime",
            &["query".as_ref(), "filetype".as_ref(), path.as_os_str()],
        )?
    };
    let desktop_id = output(
        "xdg-mime",
        &["query".as_ref(), "default".as_ref(), mime.as_ref()],
    )?;
    let file = desktop_file(&desktop_id, &data_dirs())?;
    let entry = parse_desktop(&std::fs::read_to_string(file).ok()?);
    if !entry.terminal {
        return None;
    }
    let program = expand_exec(entry.exec.as_deref()?, path);
    if program.is_empty() {
        return None;
    }
    let terminal = terminal_prefix(
        std::env::var("TERMINAL").ok().filter(|t| !t.is_empty()),
        |name| find_in_path(name).is_some(),
    )?;
    let mut command: Vec<OsString> = terminal.into_iter().map(OsString::from).collect();
    command.extend(program);
    Some(command)
}

fn spawn_detached(command: &[OsString]) -> io::Result<()> {
    let (program, args) = command
        .split_first()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "empty command"))?;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", program.to_string_lossy())))?;
    // Reaped when it ends, so that it never stays a zombie of the launcher
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// The first line a command prints, trimmed; `None` when it fails or prints nothing.
fn output(program: &str, args: &[&std::ffi::OsStr]) -> Option<String> {
    let out = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().next()?.trim();
    (out.status.success() && !line.is_empty()).then(|| line.to_string())
}

/// `$XDG_DATA_HOME` (default `~/.local/share`), then each of `$XDG_DATA_DIRS` (default
/// `/usr/local/share:/usr/share`), in the order the specification searches them.
fn data_dirs() -> Vec<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let mut dirs = Vec::new();
    if let Some(home) = var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| var("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    {
        dirs.push(home);
    }
    let system = var("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    dirs.extend(std::env::split_paths(&system));
    dirs
}

/// The `.desktop` file of `id` in the `applications/` folder of the first of `dirs` that has
/// it. An id `a-b.desktop` may also be `a/b.desktop`.
fn desktop_file(id: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let nested = id.replacen('-', "/", 1);
    dirs.iter()
        .flat_map(|dir| {
            let apps = dir.join("applications");
            [apps.join(id), apps.join(&nested)]
        })
        .find(|file| file.is_file())
}

/// What the launcher needs of a `.desktop` file.
#[derive(Debug, Default, PartialEq)]
pub struct DesktopEntry {
    pub exec: Option<String>,
    pub terminal: bool,
}

/// Reads the `[Desktop Entry]` group of a `.desktop` file; the actions' groups are ignored.
pub fn parse_desktop(text: &str) -> DesktopEntry {
    let mut entry = DesktopEntry::default();
    let mut in_entry = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "Exec" => entry.exec = Some(value.trim().to_string()),
            "Terminal" => entry.terminal = value.trim().eq_ignore_ascii_case("true"),
            _ => {}
        }
    }
    entry
}

/// The arguments of an `Exec` line for `path`: split as the specification quotes them, `%f
/// %F %u %U` replaced by the path, `%%` by `%`, and the other field codes dropped.
pub fn expand_exec(exec: &str, path: &Path) -> Vec<OsString> {
    let mut out = Vec::new();
    for word in split_exec(exec) {
        match word.as_str() {
            "%f" | "%F" | "%u" | "%U" => out.push(path.as_os_str().to_owned()),
            _ => {
                let mut text = String::new();
                let mut chars = word.chars();
                while let Some(c) = chars.next() {
                    if c != '%' {
                        text.push(c);
                        continue;
                    }
                    match chars.next() {
                        Some('%') => text.push('%'),
                        Some('f' | 'F' | 'u' | 'U') => text.push_str(&path.to_string_lossy()),
                        _ => {} // %i %c %k and the deprecated ones
                    }
                }
                if !text.is_empty() {
                    out.push(text.into());
                }
            }
        }
    }
    out
}

/// Splits an `Exec` line into words: spaces separate them, double quotes group them, and a
/// backslash in quotes escapes the next character.
fn split_exec(exec: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut started) = (false, false);
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            '\\' if quoted => {
                if let Some(next) = chars.next() {
                    word.push(next);
                }
            }
            ' ' | '\t' if !quoted => {
                if started || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                started = false;
            }
            _ => word.push(c),
        }
    }
    if started || !word.is_empty() {
        words.push(word);
    }
    words
}

/// The terminal to run a program in, as the words before the program: `xdg-terminal-exec`,
/// then `$TERMINAL -e`, then the first of the usual terminals that `exists`.
pub fn terminal_prefix(
    env_terminal: Option<String>,
    exists: impl Fn(&str) -> bool,
) -> Option<Vec<String>> {
    if exists("xdg-terminal-exec") {
        return Some(vec!["xdg-terminal-exec".into()]);
    }
    if let Some(terminal) = env_terminal.filter(|t| exists(t)) {
        return Some(vec![terminal, "-e".into()]);
    }
    const KNOWN: [(&str, &[&str]); 8] = [
        ("foot", &[]),
        ("kitty", &[]),
        ("alacritty", &["-e"]),
        ("wezterm", &["start", "--"]),
        ("gnome-terminal", &["--"]),
        ("konsole", &["-e"]),
        ("xfce4-terminal", &["-x"]),
        ("xterm", &["-e"]),
    ];
    KNOWN
        .iter()
        .find(|(name, _)| exists(name))
        .map(|(name, args)| {
            std::iter::once(*name)
                .chain(args.iter().copied())
                .map(String::from)
                .collect()
        })
}

/// `name` in `$PATH`, or itself when it is a path to a file.
fn find_in_path(name: &str) -> Option<PathBuf> {
    if name.contains('/') {
        return Path::new(name).is_file().then(|| name.into());
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|file| file.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_desktop_file_is_read_from_its_entry_group_only() {
        let text = "# yazi\n[Desktop Entry]\nName=Yazi\nTerminal = true\nExec=yazi %f\n\n\
                    [Desktop Action New]\nExec=other\nTerminal=false\n";
        assert_eq!(
            parse_desktop(text),
            DesktopEntry {
                exec: Some("yazi %f".into()),
                terminal: true
            }
        );
        assert!(!parse_desktop("[Desktop Entry]\nExec=thunar %U\n").terminal);
    }

    #[test]
    fn the_exec_line_receives_the_path_and_loses_the_other_field_codes() {
        let path = Path::new("/home/a b/game");
        let words = |exec: &str| -> Vec<String> {
            expand_exec(exec, path)
                .into_iter()
                .map(|w| w.into_string().unwrap())
                .collect()
        };
        assert_eq!(words("yazi %f"), ["yazi", "/home/a b/game"]);
        assert_eq!(
            words("nnn %U --icon %i %c"),
            ["nnn", "/home/a b/game", "--icon"]
        );
        assert_eq!(words("ranger"), ["ranger"]);
        assert_eq!(
            words(r#""/opt/my fm/bin" --title "a \"b\"" 100%% --path=%f"#),
            [
                "/opt/my fm/bin",
                "--title",
                r#"a "b""#,
                "100%",
                "--path=/home/a b/game"
            ]
        );
    }

    #[test]
    fn the_terminal_is_found_in_the_order_of_preference() {
        let only = |names: &'static [&'static str]| move |n: &str| names.contains(&n);
        assert_eq!(
            terminal_prefix(Some("kitty".into()), only(&["xdg-terminal-exec", "kitty"])),
            Some(vec!["xdg-terminal-exec".to_string()])
        );
        assert_eq!(
            terminal_prefix(Some("kitty".into()), only(&["kitty", "foot"])),
            Some(vec!["kitty".to_string(), "-e".to_string()])
        );
        assert_eq!(
            terminal_prefix(Some("absent".into()), only(&["xterm", "wezterm"])),
            Some(["wezterm", "start", "--"].map(String::from).to_vec())
        );
        assert_eq!(terminal_prefix(None, only(&[])), None);
    }

    #[test]
    fn a_desktop_id_is_found_in_the_first_data_folder_that_has_it() {
        let dir = tempfile::tempdir().unwrap();
        let (home, system) = (dir.path().join("home"), dir.path().join("usr"));
        for d in [&home, &system] {
            std::fs::create_dir_all(d.join("applications/kde")).unwrap();
        }
        std::fs::write(system.join("applications/yazi.desktop"), "").unwrap();
        std::fs::write(system.join("applications/kde/dolphin.desktop"), "").unwrap();
        let dirs = [home.clone(), system.clone()];
        assert_eq!(
            desktop_file("yazi.desktop", &dirs),
            Some(system.join("applications/yazi.desktop"))
        );
        std::fs::write(home.join("applications/yazi.desktop"), "").unwrap();
        assert_eq!(
            desktop_file("yazi.desktop", &dirs),
            Some(home.join("applications/yazi.desktop"))
        );
        assert_eq!(
            desktop_file("kde-dolphin.desktop", &dirs),
            Some(system.join("applications/kde/dolphin.desktop"))
        );
        assert_eq!(desktop_file("none.desktop", &dirs), None);
    }

    /// What this machine would run for a folder, without running it:
    /// `cargo test reveal -- --ignored --nocapture`.
    #[test]
    #[ignore = "reads this machine's own settings"]
    fn print_the_command_for_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        println!("folder: {:?}", command_for(dir.path()));
        let file = dir.path().join("a.log");
        std::fs::write(&file, "x").unwrap();
        println!("log: {:?}", command_for(&file));
    }
}
