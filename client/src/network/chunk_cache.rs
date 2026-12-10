//! The chunks of the servers the player joined, kept on disk under the game folder
//! (`cache/worlds/<key>/`), by the key a server gives its world (`AuthRegisterResponse::
//! world_cache`): a server joined again is told, after the authentication, which chunks the
//! client holds near its spawn, with the hash of each (`ClientToServerMessage::CachedChunks`),
//! and sends those unchanged since as a position only (`ServerToClientMessage::ChunksUnchanged`),
//! which the client reads back from here. One it can no longer read is asked again
//! (`ClientToServerMessage::ResendChunks`).
//!
//! The chunks of a session are written when it ends, merged into those kept before, the nearest
//! to the spawn first, `MAX_CACHE_BYTES` in all: the worlds least recently written are dropped
//! first. Only the chunks of varied cells are kept: one of a single kind of cell weighs a few
//! bytes on the wire.
//!
//! The lobby of the official network shows the same map at each visit: `load_cached_chunks`
//! gives its chunks around a place before any connection, and `last_spawn` where the player
//! last arrived in it.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use web_time::Instant;

use bevy::math::{IVec3, Vec3};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use shared::messages::{ClientToServerMessage, MAX_CACHED_CHUNKS};
use shared::world::{world_position_to_chunk_position, Chunk};
use shared::{decode_stored, encode_stored, GameFolderPaths};

use crate::network::world::DecodingChunkMessages;
use crate::world::ClientWorldMap;

/// Where the worlds are kept, in the game folder.
pub const CACHE_FOLDER: &str = "cache/worlds";
/// The most bytes the chunks of every world take on disk, and those of one world.
pub const MAX_CACHE_BYTES: u64 = 64 * 1024 * 1024;
/// The positions and hashes of the chunks of a world, and where they are in `CHUNKS_FILE`.
const INDEX_FILE: &str = "index.bin";
/// The chunks of a world, each encoded as the files of a save (`shared::encode_stored`: bincode,
/// lz4), one after the other.
const CHUNKS_FILE: &str = "chunks.bin";
/// The key of the world each server address last gave (`key_of_server`).
const SERVERS_FILE: &str = "servers.ron";
/// The version of `INDEX_FILE`: one of another version is no cache.
const FORMAT: u32 = 1;

/// Where a chunk is in `CHUNKS_FILE`, and the hash of its cells (`Chunk::content_hash`).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    hash: u64,
    offset: u64,
    len: u32,
}

#[derive(Serialize, Deserialize, Default)]
struct Index {
    format: u32,
    /// Where the player last arrived in the world.
    spawn: Option<Vec3>,
    chunks: Vec<(IVec3, Entry)>,
}

/// The folder of the world `key` in the game folder of `paths`.
pub fn world_folder(paths: &GameFolderPaths, key: u64) -> PathBuf {
    paths
        .game_folder_path
        .join(CACHE_FOLDER)
        .join(format!("{key:016x}"))
}

/// The chunks of a world kept on disk, read one by one by position.
pub struct CachedWorld {
    folder: PathBuf,
    spawn: Option<Vec3>,
    index: HashMap<IVec3, Entry>,
    /// `CHUNKS_FILE`, once opened.
    file: Mutex<Option<File>>,
    /// How many chunks were read back (`load`).
    loaded: AtomicUsize,
}

impl CachedWorld {
    /// The world kept in `folder`: an empty one when there is none, or none that can be read.
    pub fn open(folder: &Path) -> Self {
        let index = fs::read(folder.join(INDEX_FILE))
            .ok()
            .and_then(|bytes| decode_stored::<Index>(&bytes).ok())
            .filter(|index| index.format == FORMAT)
            .unwrap_or_default();
        Self {
            folder: folder.to_path_buf(),
            spawn: index.spawn,
            index: index.chunks.into_iter().collect(),
            file: Mutex::new(None),
            loaded: AtomicUsize::new(0),
        }
    }

    /// How many chunks were read back so far.
    pub fn loaded(&self) -> usize {
        self.loaded.load(Ordering::Relaxed)
    }

    /// Where the player last arrived in the world.
    pub fn spawn(&self) -> Option<Vec3> {
        self.spawn
    }

    /// How many chunks are kept.
    pub fn len(&self) -> usize {
        self.index.len()
    }

    /// The positions and hashes of the chunks kept, the `most` nearest to the chunk `center`
    /// first.
    pub fn held_near(&self, center: IVec3, most: usize) -> Vec<(IVec3, u64)> {
        let mut held: Vec<(IVec3, u64)> = self
            .index
            .iter()
            .map(|(&position, entry)| (position, entry.hash))
            .collect();
        held.sort_by_key(|(position, _)| (*position - center).length_squared());
        held.truncate(most);
        held
    }

    /// The bytes of the chunk at `position` as kept, unread.
    fn raw(&self, position: IVec3) -> Option<(Entry, Vec<u8>)> {
        let entry = *self.index.get(&position)?;
        let mut file = self.file.lock().unwrap_or_else(|e| e.into_inner());
        if file.is_none() {
            *file = File::open(self.folder.join(CHUNKS_FILE)).ok();
        }
        let file = file.as_mut()?;
        let mut bytes = vec![0; entry.len as usize];
        file.seek(SeekFrom::Start(entry.offset)).ok()?;
        file.read_exact(&mut bytes).ok()?;
        Some((entry, bytes))
    }

    /// The chunk at `position`, when it is kept and reads back as the hash it was kept with.
    pub fn load(&self, position: IVec3) -> Option<Chunk> {
        let (entry, bytes) = self.raw(position)?;
        let chunk = decode_stored::<Chunk>(&bytes).ok()?;
        if chunk.content_hash() != entry.hash {
            return None;
        }
        self.loaded.fetch_add(1, Ordering::Relaxed);
        Some(chunk)
    }

    /// The chunks kept within `radius` chunks of `center` (a cube), as a `ClientWorldMap` takes
    /// them (`ChunkMap::insert_chunk`), the nearest first.
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "for the preloading of a world to enter")
    )]
    pub fn load_around(&self, center: IVec3, radius: i32) -> Vec<(IVec3, Chunk)> {
        let mut positions: Vec<IVec3> = self
            .index
            .keys()
            .copied()
            .filter(|position| (*position - center).abs().max_element() <= radius)
            .collect();
        positions.sort_by_key(|position| (*position - center).length_squared());
        positions
            .into_iter()
            .filter_map(|position| Some((position, self.load(position)?)))
            .collect()
    }
}

/// The chunks of the world `key` kept within `radius` chunks of `center` (a cube), the nearest
/// first, ready for `ClientWorldMap::blocks` (`ChunkMap::insert_chunk`). Reads the disk: call
/// it from a thread.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "for the preloading of a world to enter")
)]
pub fn load_cached_chunks(
    paths: &GameFolderPaths,
    key: u64,
    center: IVec3,
    radius: i32,
) -> Vec<(IVec3, Chunk)> {
    CachedWorld::open(&world_folder(paths, key)).load_around(center, radius)
}

/// Where the player last arrived in the world `key`, if it was kept.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "for the preloading of a world to enter")
)]
pub fn last_spawn(paths: &GameFolderPaths, key: u64) -> Option<Vec3> {
    CachedWorld::open(&world_folder(paths, key)).spawn()
}

/// The key of the world the server at `address` (`host:port`, as dialed) gave when it was
/// last joined.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "for the preloading of a world to enter")
)]
pub fn key_of_server(paths: &GameFolderPaths, address: &str) -> Option<u64> {
    read_servers(paths).get(address).copied()
}

fn read_servers(paths: &GameFolderPaths) -> HashMap<String, u64> {
    fs::read_to_string(paths.game_folder_path.join(CACHE_FOLDER).join(SERVERS_FILE))
        .ok()
        .and_then(|text| ron::from_str(&text).ok())
        .unwrap_or_default()
}

/// Notes that the server at `address` gave the key `key`.
fn remember_server(paths: &GameFolderPaths, address: &str, key: u64) -> io::Result<()> {
    let mut servers = read_servers(paths);
    if servers.get(address) == Some(&key) {
        return Ok(());
    }
    servers.insert(address.to_string(), key);
    let folder = paths.game_folder_path.join(CACHE_FOLDER);
    fs::create_dir_all(&folder)?;
    let text = ron::to_string(&servers).map_err(io::Error::other)?;
    write_replacing(&folder.join(SERVERS_FILE), text.as_bytes())
}

/// Writes `bytes` to `path` through a file beside it, renamed over it: a crash leaves the old
/// file or the new one.
fn write_replacing(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, bytes)?;
    fs::rename(&temporary, path)
}

/// Keeps `chunks`, received from the world `key`, with those kept of it before but not among
/// them, the nearest to `spawn` first, `MAX_CACHE_BYTES` at most; then drops the worlds least
/// recently kept while they all take more. Chunks of a single kind of cell are left out.
pub fn save_world(
    paths: &GameFolderPaths,
    key: u64,
    spawn: Option<Vec3>,
    chunks: Vec<(IVec3, Chunk)>,
) -> io::Result<SavedWorld> {
    let folder = world_folder(paths, key);
    let old = CachedWorld::open(&folder);
    let mut kept: HashMap<IVec3, (u64, Vec<u8>)> = HashMap::new();
    for (position, chunk) in chunks {
        if chunk.uniform().is_some() {
            continue;
        }
        kept.insert(position, (chunk.content_hash(), encode_stored(&chunk)));
    }
    let new = kept.len();
    for &position in old.index.keys() {
        if let std::collections::hash_map::Entry::Vacant(vacant) = kept.entry(position) {
            if let Some((entry, bytes)) = old.raw(position) {
                vacant.insert((entry.hash, bytes));
            }
        }
    }
    drop(old);
    let center = spawn.map_or(IVec3::ZERO, world_position_to_chunk_position);
    let mut ordered: Vec<(IVec3, (u64, Vec<u8>))> = kept.into_iter().collect();
    ordered.sort_by_key(|(position, _)| (*position - center).length_squared());

    let mut data = Vec::new();
    let mut index = Index {
        format: FORMAT,
        spawn,
        chunks: Vec::new(),
    };
    for (position, (hash, bytes)) in ordered {
        if (data.len() + bytes.len()) as u64 > MAX_CACHE_BYTES {
            break;
        }
        index.chunks.push((
            position,
            Entry {
                hash,
                offset: data.len() as u64,
                len: bytes.len() as u32,
            },
        ));
        data.extend_from_slice(&bytes);
    }
    fs::create_dir_all(&folder)?;
    // the chunks first: an index read with the chunks of before reads chunks whose hash is
    // not theirs, which are asked again
    write_replacing(&folder.join(CHUNKS_FILE), &data)?;
    write_replacing(&folder.join(INDEX_FILE), &encode_stored(&index))?;
    let saved = SavedWorld {
        chunks: index.chunks.len(),
        new,
        bytes: data.len() as u64,
    };
    trim(paths, &folder)?;
    Ok(saved)
}

/// What `save_world` kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedWorld {
    /// The chunks kept in all, and those of them from the session.
    pub chunks: usize,
    pub new: usize,
    /// The bytes of their file.
    pub bytes: u64,
}

/// Drops the worlds least recently kept, never `current`, while they all take more than
/// `MAX_CACHE_BYTES`.
fn trim(paths: &GameFolderPaths, current: &Path) -> io::Result<()> {
    let mut worlds = Vec::new();
    for entry in fs::read_dir(paths.game_folder_path.join(CACHE_FOLDER))? {
        let path = entry?.path();
        if !path.is_dir() {
            continue;
        }
        let size: u64 = [INDEX_FILE, CHUNKS_FILE]
            .iter()
            .filter_map(|file| fs::metadata(path.join(file)).ok())
            .map(|metadata| metadata.len())
            .sum();
        let written = fs::metadata(path.join(INDEX_FILE))
            .and_then(|metadata| metadata.modified())
            .ok();
        worlds.push((written, size, path));
    }
    let mut total: u64 = worlds.iter().map(|(_, size, _)| size).sum();
    // the oldest first, those never written in full before all
    worlds.sort_by_key(|(written, _, _)| *written);
    for (_, size, path) in worlds {
        if total <= MAX_CACHE_BYTES {
            break;
        }
        if path == current {
            continue;
        }
        info!("Dropping the chunks kept of {path:?}");
        fs::remove_dir_all(&path)?;
        total -= size;
    }
    Ok(())
}

/// The world of the session, kept on disk: the chunks the server says are unchanged are read
/// from it, and those of the session are written into it when it ends.
#[derive(Resource)]
pub struct SessionCache {
    pub key: u64,
    /// Where the player arrived.
    pub spawn: Option<Vec3>,
    pub world: Arc<CachedWorld>,
}

/// Opens the world `key` the server at `address` gave, notes the key for the address, and
/// tells the server the chunks held around `spawn`, the `MAX_CACHED_CHUNKS` nearest
/// (`CachedChunks`, sent even when none is held: the server waits for it before it sends any
/// chunk).
pub fn open_session_cache(
    paths: &GameFolderPaths,
    key: u64,
    address: Option<&str>,
    spawn: Option<Vec3>,
) -> (SessionCache, ClientToServerMessage) {
    let began = Instant::now();
    let world = CachedWorld::open(&world_folder(paths, key));
    // a page keeps no cache: it has no files
    if let Some(address) = address.filter(|_| !crate::web::IS_WEB) {
        if let Err(e) = remember_server(paths, address, key) {
            warn!("Cannot note the world of {address}: {e}");
        }
    }
    let center = spawn
        .or(world.spawn())
        .map_or(IVec3::ZERO, world_position_to_chunk_position);
    let held = world.held_near(center, MAX_CACHED_CHUNKS);
    info!(
        "The world {key:016x} has {} chunks kept, telling the server of {} ({:?})",
        world.len(),
        held.len(),
        began.elapsed()
    );
    (
        SessionCache {
            key,
            spawn,
            world: Arc::new(world),
        },
        ClientToServerMessage::CachedChunks(held),
    )
}

/// Writes the chunks of the session that ends into its world on a thread, before they are
/// forgotten (`clear_resources`).
pub fn save_session_cache(
    cache: Option<Res<SessionCache>>,
    world_map: Res<ClientWorldMap>,
    paths: Option<Res<GameFolderPaths>>,
    decoding: Option<Res<DecodingChunkMessages>>,
    mut commands: Commands,
) {
    let (Some(cache), Some(paths)) = (cache, paths) else {
        return;
    };
    commands.remove_resource::<SessionCache>();
    // a page keeps no cache: it has no files
    if crate::web::IS_WEB {
        return;
    }
    if let Some(decoding) = decoding {
        info!(
            "The session received {} KiB on the chunk channel and read {} chunks from the cache",
            decoding.received_bytes() / 1024,
            cache.world.loaded()
        );
    }
    let chunks: Vec<(IVec3, Chunk)> = world_map
        .blocks
        .chunk_positions()
        .filter_map(|position| {
            let chunk = world_map.blocks.chunk(position)?;
            chunk.uniform().is_none().then(|| (position, chunk.clone()))
        })
        .collect();
    let (paths, key, spawn) = (paths.clone(), cache.key, cache.spawn);
    let spawned = std::thread::Builder::new()
        .name("chunk cache".into())
        .spawn(move || {
            let began = Instant::now();
            match save_world(&paths, key, spawn, chunks) {
                Ok(saved) => info!(
                    "Kept {} chunks of the world {key:016x} ({} from the session, {} KiB) in {:?}",
                    saved.chunks,
                    saved.new,
                    saved.bytes / 1024,
                    began.elapsed()
                ),
                Err(e) => warn!("Cannot keep the chunks of the world {key:016x}: {e}"),
            }
        });
    if let Err(e) = spawned {
        warn!("Cannot start a thread to keep the chunks of the world: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::{BlockData, BlockDirection, BlockId};

    fn paths(dir: &tempfile::TempDir) -> GameFolderPaths {
        GameFolderPaths {
            game_folder_path: dir.path().to_path_buf(),
            assets_folder_path: dir.path().join("assets"),
        }
    }

    /// A chunk of varied cells, told apart by `seed`.
    fn varied(seed: i32) -> Chunk {
        let mut chunk = Chunk::new();
        let block = |id| BlockData::new(id, BlockDirection::Front);
        chunk.set(IVec3::new(seed.rem_euclid(16), 0, 0), block(BlockId::Stone));
        chunk.set(IVec3::new(1, 2, 3), block(BlockId::Dirt));
        chunk
    }

    #[test]
    fn kept_chunks_read_back_with_their_hash_and_the_spawn() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(&dir);
        let chunks: Vec<(IVec3, Chunk)> = (0..5)
            .map(|x| (IVec3::new(x, 4, 0), varied(x)))
            .chain([(IVec3::new(9, 9, 9), Chunk::new())])
            .collect();
        let spawn = Vec3::new(1.0, 70.0, 1.0);
        let saved = save_world(&paths, 7, Some(spawn), chunks.clone()).unwrap();
        assert_eq!((saved.chunks, saved.new), (5, 5));

        assert_eq!(last_spawn(&paths, 7), Some(spawn));
        let world = CachedWorld::open(&world_folder(&paths, 7));
        // air is not kept
        assert_eq!(world.len(), 5);
        let held = world.held_near(IVec3::new(0, 4, 0), 2);
        assert_eq!(
            held,
            vec![
                (IVec3::new(0, 4, 0), varied(0).content_hash()),
                (IVec3::new(1, 4, 0), varied(1).content_hash()),
            ]
        );
        assert_eq!(world.load(IVec3::new(3, 4, 0)), Some(varied(3)));
        assert_eq!(world.load(IVec3::new(9, 9, 9)), None);
        let around = load_cached_chunks(&paths, 7, IVec3::new(0, 4, 0), 1);
        assert_eq!(
            around,
            vec![
                (IVec3::new(0, 4, 0), varied(0)),
                (IVec3::new(1, 4, 0), varied(1))
            ]
        );
        // another world
        assert!(load_cached_chunks(&paths, 8, IVec3::ZERO, 10).is_empty());
    }

    #[test]
    fn a_new_session_replaces_its_chunks_and_keeps_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(&dir);
        let at = |x| IVec3::new(x, 0, 0);
        save_world(
            &paths,
            1,
            None,
            vec![(at(0), varied(0)), (at(1), varied(1))],
        )
        .unwrap();
        // the chunk at 1 changed
        let saved = save_world(
            &paths,
            1,
            None,
            vec![(at(1), varied(5)), (at(2), varied(2))],
        )
        .unwrap();
        assert_eq!((saved.chunks, saved.new), (3, 2));
        let world = CachedWorld::open(&world_folder(&paths, 1));
        assert_eq!(world.load(at(0)), Some(varied(0)));
        assert_eq!(world.load(at(1)), Some(varied(5)));
        assert_eq!(world.load(at(2)), Some(varied(2)));
    }

    #[test]
    fn a_chunk_that_does_not_read_back_as_its_hash_is_not_used() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(&dir);
        save_world(&paths, 1, None, vec![(IVec3::ZERO, varied(0))]).unwrap();
        let chunks = world_folder(&paths, 1).join(CHUNKS_FILE);
        let mut bytes = fs::read(&chunks).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0xff;
        fs::write(&chunks, bytes).unwrap();
        assert_eq!(
            CachedWorld::open(&world_folder(&paths, 1)).load(IVec3::ZERO),
            None
        );
        // and a folder without files is an empty world
        assert_eq!(CachedWorld::open(&world_folder(&paths, 2)).len(), 0);
    }

    #[test]
    fn the_key_of_each_server_is_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(&dir);
        assert_eq!(key_of_server(&paths, "play.example:25000"), None);
        let (cache, message) = open_session_cache(&paths, 42, Some("play.example:25000"), None);
        assert_eq!(cache.key, 42);
        assert!(matches!(message, ClientToServerMessage::CachedChunks(held) if held.is_empty()));
        assert_eq!(key_of_server(&paths, "play.example:25000"), Some(42));
    }
}
