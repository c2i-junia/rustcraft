//! What the device keeps of a world's cloud, beside the world in its folder (`cloud.ron`, which
//! the archive leaves out): whether its cloud is on, its id in the cloud, and what was synced
//! last. A world without the file has its cloud off: nothing of it is ever sent.

use std::fs;
use std::io;
use std::path::Path;
use std::time::SystemTime;

use rustcraft_protocol::cloud::CloudWorld;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The file of the device beside a world.
pub const CLOUD_FILE: &str = "cloud.ron";

/// `cloud.ron`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudFile {
    /// Whether the world goes to the cloud: off until the player turns it on.
    #[serde(default)]
    pub enabled: bool,
    /// The world's id in the cloud, made when its cloud is first turned on.
    pub id: Uuid,
    /// The revision of the cloud the folder held at the last sync, none before the first.
    #[serde(default)]
    pub revision: Option<u64>,
    /// The fingerprint of the folder's archive at the last sync.
    #[serde(default)]
    pub fingerprint: Option<String>,
    /// The folder's [`stamp`] at the last sync: while it is the same, the folder did not change
    /// and needs no archive to tell.
    #[serde(default)]
    pub stamp: Option<(u64, u64)>,
}

/// A world's file, off, with a new id: never the id of another world.
impl Default for CloudFile {
    fn default() -> Self {
        Self {
            enabled: false,
            id: Uuid::new_v4(),
            revision: None,
            fingerprint: None,
            stamp: None,
        }
    }
}

impl CloudFile {
    /// The file of the world in `folder`; none when it has none or it cannot be read, which
    /// means the cloud is off.
    pub fn load(folder: &Path) -> Option<Self> {
        let text = fs::read_to_string(folder.join(CLOUD_FILE)).ok()?;
        ron::from_str(&text).ok()
    }

    pub fn save(&self, folder: &Path) -> io::Result<()> {
        let text = ron::ser::to_string_pretty(self, Default::default())
            .map_err(|e| io::Error::other(e.to_string()))?;
        let temporary = folder.join(format!("{CLOUD_FILE}.tmp"));
        fs::write(&temporary, text)?;
        fs::rename(temporary, folder.join(CLOUD_FILE))
    }

    /// Notes that the folder holds `revision` of the cloud, whose archive is `fingerprint`.
    pub fn synced(&mut self, folder: &Path, revision: u64, fingerprint: String) {
        self.revision = Some(revision);
        self.fingerprint = Some(fingerprint);
        self.stamp = stamp(folder);
    }
}

/// When the folder last changed and how big it is: the latest change of any of its files, in
/// milliseconds, and their bytes. The game's own file does not count.
pub fn stamp(folder: &Path) -> Option<(u64, u64)> {
    fn walk(folder: &Path, top: bool, latest: &mut u64, bytes: &mut u64) -> io::Result<()> {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            if top && entry.file_name() == CLOUD_FILE {
                continue;
            }
            let meta = entry.metadata()?;
            if meta.is_dir() {
                walk(&entry.path(), false, latest, bytes)?;
            } else if meta.is_file() {
                *bytes += meta.len();
                let modified = meta
                    .modified()?
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .map_or(0, |time| time.as_millis() as u64);
                *latest = (*latest).max(modified);
            }
        }
        Ok(())
    }
    let (mut latest, mut bytes) = (0, 0);
    walk(folder, true, &mut latest, &mut bytes).ok()?;
    Some((latest, bytes))
}

/// What to do with a world whose cloud is on, given what the cloud keeps of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncAction {
    /// Both sides hold the same world.
    Nothing,
    /// The device's world is newer: send it, over the revision of the cloud it was made from.
    Upload { base: Option<u64> },
    /// The cloud's world is newer and the device's did not change: take it.
    Download,
    /// Both changed since the last sync: the player chooses.
    Conflict,
    /// The world was synced, then deleted from the cloud (on the site): its cloud is turned off,
    /// rather than the world sent again.
    Gone,
}

/// What to do with a world: its `file` (none: its cloud is off), whether its folder changed
/// since the last sync, and the cloud's copy, if any.
pub fn decide(file: Option<&CloudFile>, changed: bool, cloud: Option<&CloudWorld>) -> SyncAction {
    let Some(file) = file.filter(|file| file.enabled) else {
        return SyncAction::Nothing;
    };
    match (file.revision, cloud) {
        // never synced, and the cloud does not have it: its first upload
        (None, None) => SyncAction::Upload { base: None },
        (Some(_), None) => SyncAction::Gone,
        (Some(synced), Some(cloud)) if cloud.revision == synced => {
            if changed {
                SyncAction::Upload { base: Some(synced) }
            } else {
                SyncAction::Nothing
            }
        }
        // the cloud moved on: taken when the device did not, never over a change of its own
        (Some(_), Some(_)) if !changed => SyncAction::Download,
        _ => SyncAction::Conflict,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cloud(revision: u64) -> CloudWorld {
        CloudWorld {
            id: Uuid::nil(),
            name: "w".into(),
            size: 1,
            fingerprint: String::new(),
            revision,
            game_version: None,
            device: None,
            uploaded_at: 0,
            backup: None,
        }
    }

    fn file(enabled: bool, revision: Option<u64>) -> CloudFile {
        CloudFile {
            enabled,
            revision,
            ..CloudFile::default()
        }
    }

    #[test]
    fn a_world_whose_cloud_is_off_is_never_sent() {
        for changed in [false, true] {
            for kept in [None, Some(cloud(1))] {
                assert_eq!(decide(None, changed, kept.as_ref()), SyncAction::Nothing);
                assert_eq!(
                    decide(Some(&file(false, Some(1))), changed, kept.as_ref()),
                    SyncAction::Nothing
                );
                assert_eq!(
                    decide(Some(&file(false, None)), changed, kept.as_ref()),
                    SyncAction::Nothing
                );
            }
        }
    }

    #[test]
    fn a_new_cloud_file_is_off() {
        assert!(!CloudFile::default().enabled);
        // and its id is its own
        assert_ne!(CloudFile::default().id, CloudFile::default().id);
        // and a file that says nothing of it
        let read: CloudFile =
            ron::from_str("(id: \"00000000-0000-0000-0000-000000000001\")").unwrap();
        assert!(!read.enabled);
    }

    #[test]
    fn the_side_that_changed_wins_and_both_changed_is_a_conflict() {
        let on = file(true, Some(2));
        assert_eq!(
            decide(Some(&on), false, Some(&cloud(2))),
            SyncAction::Nothing
        );
        assert_eq!(
            decide(Some(&on), true, Some(&cloud(2))),
            SyncAction::Upload { base: Some(2) }
        );
        assert_eq!(
            decide(Some(&on), false, Some(&cloud(3))),
            SyncAction::Download
        );
        assert_eq!(
            decide(Some(&on), true, Some(&cloud(3))),
            SyncAction::Conflict
        );
        // turned on for the first time
        assert_eq!(
            decide(Some(&file(true, None)), true, None),
            SyncAction::Upload { base: None }
        );
        // turned on while the cloud has a world of that id the device never synced
        assert_eq!(
            decide(Some(&file(true, None)), false, Some(&cloud(1))),
            SyncAction::Conflict
        );
        assert_eq!(decide(Some(&on), true, None), SyncAction::Gone);
    }

    #[test]
    fn the_cloud_file_is_kept_and_its_stamp_follows_the_world() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        fs::write(folder.join("world.ron"), "()").unwrap();
        let mut file = CloudFile {
            enabled: true,
            ..CloudFile::default()
        };
        file.synced(folder, 4, "ab".into());
        file.save(folder).unwrap();
        assert_eq!(CloudFile::load(folder), Some(file.clone()));
        // its own file does not change the stamp
        assert_eq!(stamp(folder), file.stamp);
        fs::write(folder.join("world.ron"), "(more)").unwrap();
        assert_ne!(stamp(folder), file.stamp);
    }
}
