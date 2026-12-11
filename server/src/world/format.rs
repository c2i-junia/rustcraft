//! What is written to a world's folder and how: the atomic write every file goes through, and
//! the types of `world.ron`. The files of the chunks are in `chunk_files`, those of the
//! players in `save`.

use bevy::log::debug;
use bevy::math::IVec3;
use ron::ser::PrettyConfig;
use serde::{Deserialize, Serialize};
use shared::players::game_mode::GameMode;
use shared::world::hostiles::Difficulty;
use shared::world::power::PowerLine;
use shared::world::{
    Chunk, Container, DroppedItem, MobId, ServerMob, WorldGenSettings, WorldSeed, Zipline,
};
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io;
use std::path::{Path, PathBuf};

use crate::mob::guardians::GuardianPlace;

// What the client reads and writes of a world's folder too (its list of worlds), in `shared` so
// that the client does not depend on the server.
pub use shared::world::meta::{
    write_atomically, write_meta, OrphanedMob, SavedWeather, WorldMeta, FORMAT_VERSION,
    TEMPORARY_SUFFIX, WORLD_FILE,
};

/// A whole world as it is loaded: the metadata and every chunk. It is also the `world.ron` of
/// the single-file format that stored the chunks as sequences of cells.
#[derive(Serialize, Deserialize, Default)]
pub struct WorldData {
    pub map: HashMap<IVec3, Chunk>,
    /// The contents of the chests, by global position. The single-file formats had none.
    #[serde(skip)]
    pub containers: HashMap<IVec3, Container>,
    pub mobs: HashMap<MobId, ServerMob>,
    pub seed: WorldSeed,
    pub name: String,
    pub time: u64,
    #[serde(default)]
    pub dropped_items: Vec<DroppedItem>,
    /// The single-file formats had none.
    #[serde(default)]
    pub weather: Option<SavedWeather>,
    /// The single-file formats had none: their worlds are of the default type, shallow as they
    /// were generated.
    #[serde(default = "WorldGenSettings::single_file")]
    pub generation: WorldGenSettings,
    /// The single-file formats had none: their worlds are normal.
    #[serde(default)]
    pub difficulty: Difficulty,
    /// The single-file formats had none: their worlds are in survival.
    #[serde(default)]
    pub game_mode: GameMode,
    /// Whether the Ember Mother was beaten: she never comes back (`mob::boss`).
    #[serde(default)]
    pub boss_defeated: bool,
    /// The places whose guardian was beaten (`WorldMeta::guardians_defeated`). The single-file
    /// formats had none.
    #[serde(default)]
    pub guardians_defeated: Vec<GuardianPlace>,
    /// The single-file formats had none: their blocks are those of `LEGACY_BLOCK_NAMES`.
    #[serde(default)]
    pub block_names: Option<Vec<String>>,
    /// The single-file formats had none: their items are those of `LEGACY_ITEM_NAMES`.
    #[serde(default)]
    pub item_names: Option<Vec<String>>,
    /// The chunks whose animals are not born yet (`WorldMeta::unborn`). The single-file
    /// formats had none.
    #[serde(default)]
    pub unborn: Vec<IVec3>,
    /// The ziplines (`WorldMeta::ziplines`). The single-file formats had none.
    #[serde(default)]
    pub ziplines: Vec<Zipline>,
    /// The overhead lines (`WorldMeta::power_lines`). The single-file formats had none.
    #[serde(default)]
    pub power_lines: Vec<PowerLine>,
    /// The names of the pack kinds of mobs the world listed (`WorldMeta::mob_names`), kept so
    /// that the next save lists them still. The single-file formats had none.
    #[serde(skip)]
    pub mob_names: Option<Vec<String>>,
    /// The mobs of kinds no loaded pack defines (`WorldMeta::orphaned_mobs`). The single-file
    /// formats had none.
    #[serde(skip)]
    pub orphaned_mobs: Vec<OrphanedMob>,
    /// What the world was made with (`WorldMeta::manifest`). The single-file formats had none.
    #[serde(skip)]
    pub manifest: Option<shared::WorldManifest>,
}

impl From<&WorldData> for WorldMeta {
    fn from(world: &WorldData) -> Self {
        Self {
            dropped_items: world.dropped_items.clone(),
            weather: world.weather,
            generation: world.generation.clone(),
            difficulty: world.difficulty,
            game_mode: world.game_mode,
            boss_defeated: world.boss_defeated,
            guardians_defeated: world.guardians_defeated.clone(),
            block_names: world.block_names.clone(),
            item_names: world.item_names.clone(),
            unborn: world.unborn.clone(),
            ziplines: world.ziplines.clone(),
            power_lines: world.power_lines.clone(),
            mob_names: world.mob_names.clone(),
            orphaned_mobs: world.orphaned_mobs.clone(),
            manifest: world.manifest.clone(),
            ..Self::new(
                world.name.clone(),
                world.seed,
                world.time,
                world.mobs.clone(),
            )
        }
    }
}

/// The world of `meta`, without its chunks.
impl From<WorldMeta> for WorldData {
    fn from(meta: WorldMeta) -> Self {
        Self {
            mobs: meta.mobs,
            seed: meta.seed,
            name: meta.name,
            time: meta.time,
            dropped_items: meta.dropped_items,
            weather: meta.weather,
            generation: meta.generation,
            difficulty: meta.difficulty,
            game_mode: meta.game_mode,
            boss_defeated: meta.boss_defeated,
            guardians_defeated: meta.guardians_defeated,
            block_names: meta.block_names,
            item_names: meta.item_names,
            unborn: meta.unborn,
            ziplines: meta.ziplines,
            power_lines: meta.power_lines,
            mob_names: meta.mob_names,
            orphaned_mobs: meta.orphaned_mobs,
            manifest: meta.manifest,
            ..Self::default()
        }
    }
}

/// Writes `world.ron` of the world stored in `world_dir` as a file to commit.
pub fn write_meta_pending(
    world_dir: &Path,
    meta: &WorldMeta,
) -> Result<PendingFile, Box<dyn std::error::Error>> {
    let serialized = ron::ser::to_string_pretty(meta, PrettyConfig::new())?;
    Ok(write_pending(
        &world_dir.join(WORLD_FILE),
        serialized.as_bytes(),
    )?)
}

/// A file written to `<path>.tmp`, neither synced nor in place yet: `commit` makes a batch of
/// them durable, then puts each in place.
pub struct PendingFile {
    tmp: PathBuf,
    path: PathBuf,
}

impl PendingFile {
    /// The file it replaces once committed.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Writes `contents` to `<path>.tmp`, to be committed with others.
pub fn write_pending(path: &Path, contents: &[u8]) -> io::Result<PendingFile> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(TEMPORARY_SUFFIX);
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, contents)?;
    Ok(PendingFile {
        tmp,
        path: path.to_owned(),
    })
}

/// Up to this many files, `commit` syncs each of them rather than the file system, which also
/// waits for whatever other programs wrote to it: tens of milliseconds for the two files of a
/// save without changed chunks.
const SYNCED_ONE_BY_ONE: usize = 16;

/// How many threads sync the files one by one: the syncs of a file system wait on each other
/// less than on the disk.
const SYNC_THREADS: usize = 8;

/// Syncs the files of `pending`, all on the file system of `dir`, then renames each over the
/// file it replaces, in order: as with `write_atomically`, a crash leaves either the old file or
/// the new one, never a truncated one. On Linux a large batch takes one sync of the file system,
/// where syncing each file costs milliseconds. The result of each file, in order.
pub fn commit(dir: &Path, pending: Vec<PendingFile>) -> Vec<io::Result<()>> {
    let all_synced = pending.len() > SYNCED_ONE_BY_ONE
        && sync_file_system(dir)
            .inspect_err(|err| debug!("Syncing the files one by one: {err}"))
            .is_ok();
    let synced: Vec<io::Result<()>> = if all_synced {
        pending.iter().map(|_| Ok(())).collect()
    } else {
        sync_each(&pending)
    };
    pending
        .into_iter()
        .zip(synced)
        .map(|(file, synced)| {
            synced?;
            std::fs::rename(&file.tmp, &file.path)
        })
        .collect()
}

/// Syncs each file of `pending` on `SYNC_THREADS` threads. The result of each file, in order.
fn sync_each(pending: &[PendingFile]) -> Vec<io::Result<()>> {
    let sync = |file: &PendingFile| OpenOptions::new().write(true).open(&file.tmp)?.sync_all();
    let per_thread = pending.len().div_ceil(SYNC_THREADS).max(1);
    std::thread::scope(|scope| {
        let threads: Vec<_> = pending
            .chunks(per_thread)
            .map(|part| scope.spawn(move || part.iter().map(sync).collect::<Vec<_>>()))
            .collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().expect("syncing a file panicked"))
            .collect()
    })
}

/// Writes to disk everything written to the file system of `dir`.
#[cfg(target_os = "linux")]
fn sync_file_system(dir: &Path) -> io::Result<()> {
    rustix::fs::syncfs(std::fs::File::open(dir)?)?;
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn sync_file_system(_: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::WeatherKind;

    #[test]
    fn write_atomically_creates_then_replaces_the_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("data.ron");

        write_atomically(&path, b"first").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"first");

        write_atomically(&path, b"second, longer").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second, longer");
        assert!(!tmp.path().join("data.ron.tmp").exists());
    }

    #[test]
    fn pending_files_replace_theirs_only_once_committed() {
        let tmp = tempfile::tempdir().unwrap();
        let (first, second) = (tmp.path().join("a.bin"), tmp.path().join("b.bin"));
        write_atomically(&first, b"old").unwrap();

        let pending = vec![
            write_pending(&first, b"new").unwrap(),
            write_pending(&second, b"added").unwrap(),
        ];
        assert_eq!(std::fs::read(&first).unwrap(), b"old");
        assert!(!second.exists());

        assert!(commit(tmp.path(), pending).iter().all(Result::is_ok));
        assert_eq!(std::fs::read(&first).unwrap(), b"new");
        assert_eq!(std::fs::read(&second).unwrap(), b"added");
        let names: Vec<_> = std::fs::read_dir(tmp.path()).unwrap().collect();
        assert_eq!(names.len(), 2, "a temporary file is left: {names:?}");
    }

    #[test]
    fn a_batch_too_large_to_sync_file_by_file_is_committed_whole() {
        let tmp = tempfile::tempdir().unwrap();
        let paths: Vec<_> = (0..=SYNCED_ONE_BY_ONE)
            .map(|i| tmp.path().join(format!("{i}.bin")))
            .collect();
        let pending = paths
            .iter()
            .map(|path| write_pending(path, b"x").unwrap())
            .collect();

        assert!(commit(tmp.path(), pending).iter().all(Result::is_ok));
        assert!(paths
            .iter()
            .all(|path| std::fs::read(path).unwrap() == b"x"));
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), paths.len());
    }

    #[test]
    fn failed_write_leaves_the_previous_file_untouched() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("data.ron");
        write_atomically(&path, b"precious").unwrap();

        // A directory squatting on the temporary name makes the new write fail early.
        std::fs::create_dir(tmp.path().join("data.ron.tmp")).unwrap();
        assert!(write_atomically(&path, b"lost").is_err());

        assert_eq!(std::fs::read(&path).unwrap(), b"precious");
    }

    #[test]
    fn the_dropped_items_are_saved_and_read_back_and_default_to_none() {
        use shared::world::{DroppedItem, ItemId, ItemStack};
        let dirt = ItemStack {
            item_id: ItemId::Dirt,
            item_type: ItemId::Dirt.get_default_type(),
            nb: 3,
        };
        let item = DroppedItem::new(
            dirt,
            bevy::math::Vec3::new(1.0, 64.5, 2.0),
            Default::default(),
        );
        let meta = WorldMeta {
            dropped_items: vec![item.clone()],
            ..WorldMeta::new("w".into(), WorldSeed(1), 0, HashMap::new())
        };
        let read: WorldMeta = ron::de::from_str(&ron::ser::to_string(&meta).unwrap()).unwrap();
        assert_eq!(read.dropped_items, vec![item]);

        let before: WorldMeta =
            ron::de::from_str(r#"(format_version: 2, name: "w", seed: (1), time: 0, mobs: {})"#)
                .unwrap();
        assert!(before.dropped_items.is_empty());
    }

    /// The overhead lines are saved and read back; a world saved before them, or without any,
    /// has none, and one without any is written as before them.
    #[test]
    fn the_power_lines_are_saved_and_read_back_and_default_to_none() {
        use bevy::math::IVec3;
        let line = PowerLine::new(IVec3::new(3, 70, -2), IVec3::new(-9, 72, 5));
        let meta = WorldMeta {
            power_lines: vec![line],
            ..WorldMeta::new("w".into(), WorldSeed(1), 0, HashMap::new())
        };
        let read: WorldMeta = ron::de::from_str(&ron::ser::to_string(&meta).unwrap()).unwrap();
        assert_eq!(read.power_lines, vec![line]);
        // and through the world loaded from it
        let world = WorldData::from(read);
        assert_eq!(world.power_lines, vec![line]);
        assert_eq!(WorldMeta::from(&world).power_lines, vec![line]);

        let before: WorldMeta =
            ron::de::from_str(r#"(format_version: 5, name: "w", seed: (1), time: 0, mobs: {})"#)
                .unwrap();
        assert!(before.power_lines.is_empty());
        let none = WorldMeta::new("w".into(), WorldSeed(1), 0, HashMap::new());
        assert!(!ron::ser::to_string(&none).unwrap().contains("power_lines"));
    }

    #[test]
    fn the_weather_is_saved_and_read_back_and_defaults_to_none() {
        let weather = SavedWeather {
            kind: WeatherKind::Thunder,
            ticks_left: 1234,
        };
        let meta = WorldMeta {
            weather: Some(weather),
            ..WorldMeta::new("w".into(), WorldSeed(1), 0, HashMap::new())
        };
        let read: WorldMeta = ron::de::from_str(&ron::ser::to_string(&meta).unwrap()).unwrap();
        assert_eq!(read.weather, Some(weather));
        // and through the world loaded from it
        let world = WorldData::from(read);
        assert_eq!(world.weather, Some(weather));
        assert_eq!(WorldMeta::from(&world).weather, Some(weather));

        let before: WorldMeta =
            ron::de::from_str(r#"(format_version: 5, name: "w", seed: (1), time: 0, mobs: {})"#)
                .unwrap();
        assert_eq!(before.weather, None);
    }

    #[test]
    fn the_difficulty_is_saved_and_read_back_and_defaults_to_normal() {
        let meta = WorldMeta {
            difficulty: Difficulty::Peaceful,
            game_mode: GameMode::Creative,
            ..WorldMeta::new("w".into(), WorldSeed(1), 0, HashMap::new())
        };
        let read: WorldMeta = ron::de::from_str(&ron::ser::to_string(&meta).unwrap()).unwrap();
        assert_eq!(read.difficulty, Difficulty::Peaceful);
        assert_eq!(read.game_mode, GameMode::Creative);
        // and through the world loaded from it
        let world = WorldData::from(read);
        assert_eq!(world.difficulty, Difficulty::Peaceful);
        assert_eq!(WorldMeta::from(&world).difficulty, Difficulty::Peaceful);
        assert_eq!(WorldMeta::from(&world).game_mode, GameMode::Creative);

        let before: WorldMeta =
            ron::de::from_str(r#"(format_version: 5, name: "w", seed: (1), time: 0, mobs: {})"#)
                .unwrap();
        assert_eq!(before.difficulty, Difficulty::Normal);
        assert_eq!(before.game_mode, GameMode::Survival);
    }

    #[test]
    fn a_mob_saved_by_a_former_version_is_still_read() {
        use shared::world::MobKind;
        let fox = ServerMob {
            depth: 1.5,
            action_ticks: 3,
            ..ServerMob::new(MobKind::Fox, Default::default())
        };
        let meta = WorldMeta::new("w".into(), WorldSeed(1), 0, HashMap::from([(7, fox)]));
        let saved = ron::ser::to_string(&meta).unwrap();
        assert!(saved.contains("depth:1.5"), "{saved}");
        assert!(saved.contains(",action_ticks:3"), "{saved}");

        // with the former name of the depth, and without the ticks of the action
        let former = saved
            .replace("depth:", "deepth:")
            .replace(",action_ticks:3", "");
        let read: WorldMeta = ron::de::from_str(&former).unwrap();
        assert_eq!(read.mobs[&7].depth, 1.5);
        assert_eq!(read.mobs[&7].action_ticks, 0);
    }

    #[test]
    fn a_tamed_mob_of_a_pack_keeps_its_owner_through_a_save() {
        use shared::world::MobKind;
        // a wyvern a mod tamed (`mobs::tame`): its owner rides it after a restart
        // and one hatched from a spawn egg still lives where it was put
        let wyvern = ServerMob {
            owner: Some("Ann".into()),
            hatched: Some(bevy::math::Vec3::new(1.0, 2.0, 3.0)),
            ..ServerMob::new(MobKind::Pack(0), Default::default())
        };
        let meta = WorldMeta::new("w".into(), WorldSeed(1), 0, HashMap::from([(7, wyvern)]));
        let saved = ron::ser::to_string(&meta).unwrap();
        let read: WorldMeta = ron::de::from_str(&saved).unwrap();
        assert_eq!(read.mobs[&7].kind, MobKind::Pack(0));
        assert_eq!(read.mobs[&7].owner.as_deref(), Some("Ann"));
        assert_eq!(
            read.mobs[&7].hatched,
            Some(bevy::math::Vec3::new(1.0, 2.0, 3.0))
        );
    }
}
