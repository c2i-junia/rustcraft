//! The replays saved to the game folder (`replays/`), to watch them again later: a file holds
//! a mark, the version of its format, then the replay (`SavedReplay`) in bincode.
//!
//! A file of a version the game does not read is listed, and said so, never read as another
//! one: the version changes whenever `SavedReplay` or what it holds changes, as the messages of
//! the protocol do.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use bevy::math::{IVec3, Vec3};
use serde::{Deserialize, Serialize};
use shared::messages::{ReplayView, WorldUpdate};
use shared::world::ChunkMap;
use shared::CHUNK_SIZE;
use std::collections::HashMap;

use super::tape::Reel;
use super::Playing;

/// The folder of the saved replays, in the game folder.
pub const REPLAYS_FOLDER: &str = "replays";

/// The extension of a saved replay.
pub const EXTENSION: &str = "rcreplay";

/// What a saved replay starts with.
const MARK: &[u8; 8] = b"RCREPLAY";

/// The version of the format this game writes and reads. It follows the protocol: a file
/// written by another protocol is not read.
pub fn version() -> u64 {
    u64::from(rustcraft_protocol::PROTOCOL_ID)
}

/// A replay as a file holds it: what the server said of it, its reel, and the chunks around
/// its players, as the map held them when it was saved (`map_holds`: how many frames of the
/// window had changed their blocks, and whether what came after had).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedReplay {
    /// When it was saved, in seconds since 1970.
    pub saved_at: u64,
    pub view: ReplayView,
    pub reel: Reel,
    pub chunks: WorldUpdate,
    pub map_holds: (usize, bool),
}

/// How far around a player of a replay its chunks are saved, in chunks.
const SAVED_REACH: i32 = 5;

/// The positions of the players of `reel`, where it starts and where it ends.
fn places(reel: &Reel) -> impl Iterator<Item = Vec3> + '_ {
    [&reel.opening, &reel.closing]
        .into_iter()
        .flat_map(|replica| replica.players.values())
        .filter_map(|player| player.motion.as_ref().map(|(_, motion)| motion.position))
}

/// The chunks of `map` around the players of `reel`.
fn chunks_around(reel: &Reel, map: &ChunkMap) -> WorldUpdate {
    let mut new_map = HashMap::new();
    for place in places(reel) {
        let center = (place / CHUNK_SIZE as f32).floor().as_ivec3();
        for x in -SAVED_REACH..=SAVED_REACH {
            for z in -SAVED_REACH..=SAVED_REACH {
                for y in -SAVED_REACH..=SAVED_REACH {
                    let at = center + IVec3::new(x, y, z);
                    if new_map.contains_key(&at) {
                        continue;
                    }
                    if let Some(chunk) = map.chunk(at) {
                        new_map.insert(at, chunk.clone());
                    }
                }
            }
        }
    }
    WorldUpdate {
        tick: 0,
        time: 0,
        new_map,
        mobs: HashMap::new(),
        generation: 0,
    }
}

impl SavedReplay {
    /// Where a viewer watches it from: above its first player.
    pub fn place(&self) -> Option<Vec3> {
        places(&self.reel).next().map(|at| at + Vec3::Y * 4.0)
    }

    /// How long a pass lasts, in seconds.
    pub fn seconds(&self) -> f32 {
        let ticks = self.reel.to.saturating_sub(self.reel.from) as f32;
        ticks / shared::REALTIME_TICKS_PER_SECOND as f32 / self.view.speed.max(0.05)
    }
}

/// Why a file could not be read or written.
#[derive(Debug)]
pub enum FileError {
    Io(std::io::Error),
    /// Not a saved replay.
    NotAReplay,
    /// A replay of another version of the format.
    Version(u64),
    Format(bincode::Error),
}

impl std::fmt::Display for FileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::NotAReplay => write!(f, "not a replay"),
            Self::Version(version) => write!(f, "a replay of version {version}"),
            Self::Format(error) => write!(f, "{error}"),
        }
    }
}

impl From<std::io::Error> for FileError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<bincode::Error> for FileError {
    fn from(error: bincode::Error) -> Self {
        Self::Format(error)
    }
}

/// Writes `replay` to `writer`.
pub fn write(replay: &SavedReplay, mut writer: impl Write) -> Result<(), FileError> {
    writer.write_all(MARK)?;
    writer.write_all(&version().to_le_bytes())?;
    bincode::serialize_into(&mut writer, replay)?;
    Ok(())
}

/// Reads a replay from `reader`.
pub fn read(mut reader: impl Read) -> Result<SavedReplay, FileError> {
    let mut mark = [0; 8];
    reader
        .read_exact(&mut mark)
        .map_err(|_| FileError::NotAReplay)?;
    if &mark != MARK {
        return Err(FileError::NotAReplay);
    }
    let mut version_bytes = [0; 8];
    reader.read_exact(&mut version_bytes)?;
    let version_read = u64::from_le_bytes(version_bytes);
    if version_read != version() {
        return Err(FileError::Version(version_read));
    }
    Ok(bincode::deserialize_from(reader)?)
}

/// The seconds since 1970.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Saves the replay that plays in `<game folder>/replays/`, under a name of its date that no
/// other file has, and gives its path.
pub fn save(playing: &Playing, map: &ChunkMap, game_folder: &Path) -> Result<PathBuf, FileError> {
    let folder = game_folder.join(REPLAYS_FOLDER);
    std::fs::create_dir_all(&folder)?;
    let saved_at = now();
    let replay = SavedReplay {
        saved_at,
        view: playing.view.clone(),
        reel: playing.reel.clone(),
        chunks: chunks_around(&playing.reel, map),
        map_holds: (playing.blocks, playing.after),
    };
    let stamp = chrono::DateTime::from_timestamp(saved_at as i64, 0)
        .map(|at| at.format("%Y-%m-%d_%H-%M-%S").to_string())
        .unwrap_or_else(|| saved_at.to_string());
    let mut path = folder.join(format!("{stamp}.{EXTENSION}"));
    let mut copy = 1;
    while path.exists() {
        copy += 1;
        path = folder.join(format!("{stamp}_{copy}.{EXTENSION}"));
    }
    // written beside, then moved: a file half written is never listed
    let partial = path.with_extension("part");
    {
        let file = std::fs::File::create(&partial)?;
        let mut writer = std::io::BufWriter::new(file);
        write(&replay, &mut writer)?;
        writer.flush()?;
    }
    std::fs::rename(&partial, &path)?;
    Ok(path)
}

/// A file of the folder of the replays: its path, and the replay or why it cannot be read.
pub struct Listed {
    pub path: PathBuf,
    pub replay: Result<SavedReplay, FileError>,
}

/// The saved replays of `game_folder`, the newest first.
pub fn list(game_folder: &Path) -> Vec<Listed> {
    let Ok(entries) = std::fs::read_dir(game_folder.join(REPLAYS_FOLDER)) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == EXTENSION))
        .collect();
    paths.sort();
    paths.reverse();
    paths
        .into_iter()
        .map(|path| {
            let replay = std::fs::File::open(&path)
                .map_err(FileError::from)
                .and_then(|file| read(std::io::BufReader::new(file)));
            Listed { path, replay }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay::tape::{Frame, Replica};
    use shared::messages::{LangText, ServerToClientMessage};

    fn a_replay() -> SavedReplay {
        let frames = [3, 6, 9]
            .into_iter()
            .map(|tick| Frame {
                tick,
                messages: vec![ServerToClientMessage::ChestLids(Vec::new())],
                blocks: Vec::new(),
            })
            .collect();
        let reel = Reel {
            own: 0,
            from: 3,
            to: 9,
            opening: Replica::default(),
            frames,
            after: Vec::new(),
            closing: Replica::default(),
        };
        SavedReplay {
            chunks: chunks_around(&reel, &ChunkMap::default()),
            map_holds: (reel.frames.len(), true),
            saved_at: 1,
            view: ReplayView {
                from: 3,
                to: 9,
                speed: 0.5,
                focus: vec![4],
                passes: 3,
                votes: 0,
                voters: 0,
                voted: false,
                caption: LangText::default(),
            },
            reel,
        }
    }

    #[test]
    fn a_saved_replay_reads_back_as_it_was_written() {
        let replay = a_replay();
        let mut bytes = Vec::new();
        write(&replay, &mut bytes).expect("written");
        let back = read(bytes.as_slice()).expect("read back");
        assert_eq!(back.view, replay.view);
        assert_eq!(
            (back.reel.from, back.reel.to),
            (replay.reel.from, replay.reel.to)
        );
        assert_eq!(back.reel.frames.len(), replay.reel.frames.len());
    }

    #[test]
    fn a_replay_of_another_version_or_another_file_is_refused() {
        let mut bytes = Vec::new();
        write(&a_replay(), &mut bytes).expect("written");
        let mut other = bytes.clone();
        other[MARK.len()] ^= 1;
        assert!(matches!(read(other.as_slice()), Err(FileError::Version(_))));
        assert!(matches!(
            read(&b"PNG and more bytes"[..]),
            Err(FileError::NotAReplay)
        ));
    }
}
