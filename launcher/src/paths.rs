//! Where the launcher keeps what it installs, and where the game keeps its saves.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

/// Overrides the launcher's folder: the tests and a portable install use it.
pub const HOME_VARIABLE: &str = "RUSTCRAFT_LAUNCHER_HOME";

/// The builds of the CI this launcher can run: an archive is published for each.
pub fn platform_key() -> &'static str {
    if cfg!(windows) {
        "windows-x86_64"
    } else {
        "linux-x86_64"
    }
}

/// The launcher's own folder: `~/.local/share/rustcraft-launcher` on Linux,
/// `%APPDATA%\rustcraft-launcher` on Windows.
pub fn launcher_home() -> PathBuf {
    home_with(|name| std::env::var_os(name), "rustcraft-launcher")
}

/// The folder the game uses when it is given none: Stable's, so that a player who had the game
/// before the launcher keeps worlds and settings.
pub fn default_game_folder() -> PathBuf {
    home_with(|name| std::env::var_os(name), "rustcraft")
}

fn home_with(env: impl Fn(&str) -> Option<OsString>, name: &str) -> PathBuf {
    let var = |key: &str| {
        env(key)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    if name == "rustcraft-launcher" {
        if let Some(home) = var(HOME_VARIABLE) {
            return home;
        }
    }
    let base = if cfg!(windows) {
        var("APPDATA")
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|home| home.join(".local/share")))
    };
    base.unwrap_or_default().join(name)
}

/// The folders under the launcher's home.
#[derive(Clone, Debug)]
pub struct Layout {
    pub home: PathBuf,
}

impl Layout {
    pub fn new(home: impl Into<PathBuf>) -> Self {
        Self { home: home.into() }
    }

    pub fn config(&self) -> PathBuf {
        self.home.join("launcher.json")
    }
    /// One folder per installed version, the archive unpacked.
    pub fn versions(&self) -> PathBuf {
        self.home.join("versions")
    }
    pub fn version(&self, version: &str) -> PathBuf {
        self.versions().join(version)
    }
    /// Archives being downloaded, kept between two starts to resume them.
    pub fn downloads(&self) -> PathBuf {
        self.home.join("downloads")
    }
    /// The game folders of the installations that have their own.
    pub fn profile(&self, id: &str) -> PathBuf {
        self.home.join("profiles").join(id)
    }
    /// The settings every installation shares (account, keys, video, sound...).
    pub fn shared(&self) -> PathBuf {
        self.home.join("shared")
    }
    pub fn logs(&self) -> PathBuf {
        self.home.join("logs")
    }
    pub fn backups(&self) -> PathBuf {
        self.home.join("backups")
    }
    pub fn cache(&self) -> PathBuf {
        self.home.join("cache")
    }
}

/// The game's binary in an unpacked archive.
pub fn game_binary(install: &Path) -> PathBuf {
    install.join("bin").join(if cfg!(windows) {
        "rustcraft.exe"
    } else {
        "rustcraft"
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(vars: &[(&str, &str)], name: &str) -> PathBuf {
        home_with(
            |key| {
                vars.iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| OsString::from(v))
            },
            name,
        )
    }

    #[test]
    fn the_override_moves_the_launcher_but_not_the_game() {
        let vars = [
            (HOME_VARIABLE, "/portable"),
            ("HOME", "/home/a"),
            ("APPDATA", "C:/a"),
        ];
        assert_eq!(
            with(&vars, "rustcraft-launcher"),
            PathBuf::from("/portable")
        );
        assert_ne!(with(&vars, "rustcraft"), PathBuf::from("/portable"));
    }

    #[cfg(not(windows))]
    #[test]
    fn the_game_folder_is_the_games_own_default() {
        let vars = [("HOME", "/home/a")];
        assert_eq!(
            with(&vars, "rustcraft"),
            PathBuf::from("/home/a/.local/share/rustcraft")
        );
        let vars = [("HOME", "/home/a"), ("XDG_DATA_HOME", "/data")];
        assert_eq!(with(&vars, "rustcraft"), PathBuf::from("/data/rustcraft"));
    }
}
