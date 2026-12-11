//! The worlds of a game folder: their save format, and copies of them.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct World {
    pub name: String,
    pub path: PathBuf,
    /// `format_version` of its `world.ron`; `None` when it does not say.
    pub format: Option<u32>,
    pub size: u64,
}

/// The worlds in `saves/` of a game folder, by name.
pub fn scan(game_folder: &Path) -> Vec<World> {
    let mut worlds: Vec<World> = fs::read_dir(game_folder.join("saves"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().join("world.ron").is_file())
        .map(|entry| {
            let path = entry.path();
            World {
                name: entry.file_name().to_string_lossy().into_owned(),
                format: fs::read_to_string(path.join("world.ron"))
                    .ok()
                    .and_then(|text| format_version(&text)),
                size: crate::install::size_of(&path),
                path,
            }
        })
        .collect();
    worlds.sort_by_key(|w| w.name.to_lowercase());
    worlds
}

/// `N` of `format_version: N` in a `world.ron`.
fn format_version(text: &str) -> Option<u32> {
    let rest = &text[text.find("format_version")? + "format_version".len()..];
    let rest = rest.trim_start().strip_prefix(':')?.trim_start();
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// The worlds a build of save format `format` would rewrite in its format: older ones. A world
/// whose format is unknown is counted too, since the game rewrites it as well.
pub fn older_than(worlds: &[World], format: u32) -> Vec<&World> {
    worlds
        .iter()
        .filter(|w| w.format.is_none_or(|f| f < format))
        .collect()
}

/// The worlds a build of format `format` cannot open: newer ones.
pub fn newer_than(worlds: &[World], format: u32) -> Vec<&World> {
    worlds
        .iter()
        .filter(|w| w.format.is_some_and(|f| f > format))
        .collect()
}

/// Copies `world` into `backups/<installation>/<world>/<time>` and keeps the `keep` newest
/// copies of that world. Returns the copy.
pub fn backup(
    backups: &Path,
    installation: &str,
    world: &World,
    keep: usize,
) -> io::Result<PathBuf> {
    let folder = backups.join(installation).join(&world.name);
    fs::create_dir_all(&folder)?;
    let stamp = crate::config::now();
    let mut target = folder.join(stamp.to_string());
    let mut n = 2;
    while target.exists() {
        target = folder.join(format!("{stamp}-{n}"));
        n += 1;
    }
    copy_dir(&world.path, &target)?;

    let mut copies: Vec<PathBuf> = fs::read_dir(&folder)?.flatten().map(|e| e.path()).collect();
    // `<time>` and `<time>-<n>` order as they were made
    copies.sort_by_key(|p| {
        let name = p
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let (time, n) = name.split_once('-').unwrap_or((&name, "1"));
        (
            time.parse::<u64>().unwrap_or(0),
            n.parse::<u64>().unwrap_or(0),
        )
    });
    let excess = copies.len().saturating_sub(keep);
    for old in copies.into_iter().take(excess) {
        let _ = fs::remove_dir_all(old);
    }
    Ok(target)
}

/// Copies the worlds of `from` that `to` does not have; returns how many it copied.
pub fn import(from: &Path, to: &Path) -> io::Result<usize> {
    let mut copied = 0;
    for world in scan(from) {
        let target = to.join("saves").join(&world.name);
        if !target.exists() {
            copy_dir(&world.path, &target)?;
            copied += 1;
        }
    }
    Ok(copied)
}

pub fn copy_dir(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(folder: &Path, name: &str, format: Option<u32>) {
        let path = folder.join("saves").join(name);
        fs::create_dir_all(path.join("region")).unwrap();
        let meta = match format {
            Some(f) => {
                format!("(\n    name: \"{name}\",\n    format_version: {f},\n    seed: 4,\n)")
            }
            None => format!("(name: \"{name}\", seed: 4)"),
        };
        fs::write(path.join("world.ron"), meta).unwrap();
        fs::write(path.join("region/r.0.0.bin"), [1u8; 100]).unwrap();
    }

    #[test]
    fn worlds_are_read_with_their_format() {
        let dir = tempfile::tempdir().unwrap();
        world(dir.path(), "Old", Some(8));
        world(dir.path(), "new", Some(9));
        world(dir.path(), "Ancient", None);
        fs::create_dir_all(dir.path().join("saves/not a world")).unwrap();

        let worlds = scan(dir.path());
        let names: Vec<_> = worlds.iter().map(|w| (w.name.as_str(), w.format)).collect();
        assert_eq!(
            names,
            [("Ancient", None), ("new", Some(9)), ("Old", Some(8))]
        );
        let older: Vec<_> = older_than(&worlds, 9)
            .iter()
            .map(|w| w.name.clone())
            .collect();
        assert_eq!(older, ["Ancient", "Old"]);
        assert_eq!(newer_than(&worlds, 8)[0].name, "new");
        assert!(worlds[1].size >= 100);
    }

    #[test]
    fn backups_keep_the_newest_copies() {
        let dir = tempfile::tempdir().unwrap();
        world(dir.path(), "Home", Some(8));
        let home = scan(dir.path()).remove(0);
        let backups = dir.path().join("backups");
        let mut made = Vec::new();
        for _ in 0..4 {
            made.push(backup(&backups, "nightly", &home, 3).unwrap());
        }
        assert!(made[3].join("region/r.0.0.bin").is_file());
        let left = fs::read_dir(backups.join("nightly/Home")).unwrap().count();
        assert_eq!(left, 3);
        assert!(!made[0].exists());
    }

    #[test]
    fn import_copies_only_the_missing_worlds() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("a"), dir.path().join("b"));
        world(&from, "Home", Some(8));
        world(&from, "Shared", Some(8));
        world(&to, "Shared", Some(9));
        assert_eq!(import(&from, &to).unwrap(), 1);
        assert_eq!(
            scan(&to)
                .iter()
                .find(|w| w.name == "Shared")
                .unwrap()
                .format,
            Some(9)
        );
    }
}
