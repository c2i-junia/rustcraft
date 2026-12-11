//! A new launcher, from the index: downloaded, checked, and put in place of the running one.

use std::{cmp::Ordering, path::Path};

use crate::{
    index::{compare_versions, Index, LauncherEntry},
    install::{self, Progress},
    paths::{self, Layout},
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The launcher of the index when it is newer than this one and built for this system.
pub fn newer(index: &Index) -> Option<&LauncherEntry> {
    index.launcher.as_ref().filter(|entry| {
        compare_versions(&entry.version, VERSION) == Ordering::Greater
            && entry.files.contains_key(paths::platform_key())
    })
}

/// Downloads `entry`, checks its SHA-256 and replaces the running binary with it. The new
/// launcher runs from the next start.
pub fn apply(
    layout: &Layout,
    entry: &LauncherEntry,
    progress: &Progress,
) -> Result<(), install::Error> {
    let file = entry
        .files
        .get(paths::platform_key())
        .ok_or(install::Error::NoBuildForThisSystem)?;
    let downloaded = layout
        .downloads()
        .join(format!("rustcraft-launcher-{}", entry.version));
    install::download(file, &downloaded, progress)?;
    replace(&downloaded)?;
    let _ = std::fs::remove_file(downloaded);
    Ok(())
}

fn replace(new: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(new, std::fs::Permissions::from_mode(0o755))?;
    }
    self_replace::self_replace(new)
}

/// Starts the launcher again, the new binary: the running one then quits.
pub fn restart() -> std::io::Result<()> {
    std::process::Command::new(std::env::current_exe()?).spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_newer_launcher_is_offered() {
        let key = paths::platform_key();
        let index = |version: &str| {
            Index::parse(&format!(
                r#"{{"launcher":{{"version":"{version}","files":{{"{key}":{{"url":"u","size":1,"sha256":"00"}}}}}},"versions":[]}}"#
            ))
            .unwrap()
        };
        assert!(newer(&index("99.0.0")).is_some());
        assert!(newer(&index(VERSION)).is_none());
        assert!(newer(&index("0.0.1")).is_none());
    }
}
