//! The record of the disasters of a world, `disasters.ron` beside its files: what must still
//! change for every disaster running or settling to be settled (lava to cool, sea to refill). A
//! world that loads with one settles it at once, as `/disaster stop` does: a crash or a restart
//! never leaves a drained sea or lava that never cools.

use std::path::Path;

use bevy::log::error;
use serde::{Deserialize, Serialize};

use super::edits::Patch;

const RECORD_FILE: &str = "disasters.ron";

#[derive(Debug, Default, Serialize, Deserialize)]
struct Record {
    patches: Vec<Patch>,
}

/// The leftovers recorded in the world's folder `dir`, none if it has no record.
pub fn load(dir: &Path) -> Vec<Patch> {
    let path = dir.join(RECORD_FILE);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    match ron::de::from_str::<Record>(&text) {
        Ok(record) => record.patches,
        Err(err) => {
            error!("Could not read {}: {err}", path.display());
            let _ = std::fs::rename(&path, path.with_extension("ron.corrupt"));
            Vec::new()
        }
    }
}

/// Writes the leftovers to the world's folder `dir` (none for an ephemeral world), or removes
/// the record when there are none.
pub fn save(dir: Option<&Path>, patches: &[Patch]) {
    let Some(dir) = dir else {
        return;
    };
    let path = dir.join(RECORD_FILE);
    if patches.is_empty() {
        if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
        return;
    }
    let record = Record {
        patches: patches.to_vec(),
    };
    let written = ron::ser::to_string(&record)
        .map_err(|err| err.to_string())
        .and_then(|text| {
            std::fs::create_dir_all(dir)
                .and_then(|()| shared::world::meta::write_atomically(&path, text.as_bytes()))
                .map_err(|err| err.to_string())
        });
    if let Err(err) = written {
        error!("Could not save the record of the disasters: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::IVec3;
    use shared::world::BlockId;

    #[test]
    fn a_record_reads_back_and_an_empty_one_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let patches = vec![Patch {
            base: IVec3::new(1, 60, -4),
            height: 3,
            to: Some(BlockId::Basalt),
            only_if: Some(BlockId::Lava),
        }];
        save(Some(dir.path()), &patches);
        assert_eq!(load(dir.path()), patches);
        save(Some(dir.path()), &[]);
        assert!(load(dir.path()).is_empty());
        assert!(!dir.path().join(RECORD_FILE).exists());
    }
}
