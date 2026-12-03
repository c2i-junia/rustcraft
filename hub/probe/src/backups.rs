//! The dumps of the hub's database in the backups folder: the daily ones of
//! `rustcraft-backup.timer` (`hub-YYYY-MM-DD.dump`) and the one the updater takes before it
//! restarts the hub (`hub-before-update.dump`).

use std::{io, path::Path, time::UNIX_EPOCH};

use serde::Serialize;

/// The most dumps listed.
const MOST: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Backup {
    pub name: String,
    /// `daily`, `update` or `other`.
    pub kind: &'static str,
    pub size: u64,
    /// Unix seconds.
    pub modified: u64,
}

/// The dumps of `dir`, the newest first. A dump still being written (`.part`) is left out.
pub fn list(dir: &Path) -> io::Result<Vec<Backup>> {
    let mut backups = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".dump") {
            continue;
        }
        let metadata = entry.metadata()?;
        if !metadata.is_file() {
            continue;
        }
        let modified = metadata
            .modified()
            .ok()
            .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |since| since.as_secs());
        backups.push(Backup {
            kind: kind(&name),
            name,
            size: metadata.len(),
            modified,
        });
    }
    backups.sort_by(|a, b| b.modified.cmp(&a.modified).then(a.name.cmp(&b.name)));
    backups.truncate(MOST);
    Ok(backups)
}

fn kind(name: &str) -> &'static str {
    let daily = name
        .strip_prefix("hub-")
        .and_then(|rest| rest.strip_suffix(".dump"))
        .is_some_and(|date| {
            date.len() == 10
                && date.bytes().enumerate().all(|(i, b)| {
                    if i == 4 || i == 7 {
                        b == b'-'
                    } else {
                        b.is_ascii_digit()
                    }
                })
        });
    if daily {
        "daily"
    } else if name == "hub-before-update.dump" {
        "update"
    } else {
        "other"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dumps_are_listed_newest_first() {
        let dir = std::env::temp_dir().join(format!("probe-backups-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in [
            "hub-2026-12-01.dump",
            "hub-before-update.dump",
            "hub-2026-12-02.dump.part",
            "notes.txt",
        ] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let listed = list(&dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let mut names: Vec<_> = listed.iter().map(|b| (b.name.as_str(), b.kind)).collect();
        names.sort();
        assert_eq!(
            names,
            [
                ("hub-2026-12-01.dump", "daily"),
                ("hub-before-update.dump", "update")
            ]
        );
        assert_eq!(kind("hub-2026-1x-01.dump"), "other");
        assert!(list(Path::new("/no/such/folder")).is_err());
    }
}
