//! The asset pack: every data file a browser build of the client reads, in one file the page
//! fetches whole before the game starts. `tools/dev/web-pack.py` writes it, `AssetPack::parse`
//! reads it; `web/play/README.md` says which files go in.
//!
//! The format, all integers little-endian:
//!
//! ```text
//! magic    8 bytes   b"RCPACK01"
//! count    u32       the number of files
//! index    count times, in the order of the data:
//!            len   u16       the length of the path in bytes
//!            path  len bytes the file's path under `assets/`, UTF-8, parts joined by `/`
//!                            (`graphics/title.png`), no `.`, `..` or empty part
//!            size  u32       the size of the file in bytes
//! data     the bytes of the files one after the other, in the order of the index, to the end
//! ```

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::ops::Range;
use std::path::{Component, Path, PathBuf};

/// The first bytes of an asset pack, with the version of its format.
pub const MAGIC: &[u8; 8] = b"RCPACK01";

/// The files of an asset pack, read in place from its bytes.
#[derive(Debug, Default)]
pub struct AssetPack<'a> {
    bytes: &'a [u8],
    /// The range of `bytes` of each file, by its path under `assets/`.
    files: BTreeMap<String, Range<usize>>,
}

/// Why bytes are no asset pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackError(pub(crate) String);

impl fmt::Display for PackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the asset pack is invalid: {}", self.0)
    }
}

impl std::error::Error for PackError {}

/// Reads the index of a pack, the bytes it took kept in `at`.
struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, len: usize, what: &str) -> Result<&'a [u8], PackError> {
        let end = self
            .at
            .checked_add(len)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(|| PackError(format!("it ends inside {what}")))?;
        let taken = &self.bytes[self.at..end];
        self.at = end;
        Ok(taken)
    }

    fn u16(&mut self, what: &str) -> Result<u16, PackError> {
        let bytes = self.take(2, what)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn u32(&mut self, what: &str) -> Result<u32, PackError> {
        let bytes = self.take(4, what)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }
}

impl<'a> AssetPack<'a> {
    /// The pack in `bytes`, its files borrowed from them. Fails on anything but a whole pack:
    /// another magic, an index or data cut short or followed by more bytes, a path that is not
    /// one `key` would give, or two files at one path.
    pub fn parse(bytes: &'a [u8]) -> Result<AssetPack<'a>, PackError> {
        let mut cursor = Cursor { bytes, at: 0 };
        if cursor.take(MAGIC.len(), "the magic")? != MAGIC {
            return Err(PackError(format!(
                "it does not start with {}",
                String::from_utf8_lossy(MAGIC)
            )));
        }
        let count = cursor.u32("the count of files")?;
        let mut index = Vec::new();
        for _ in 0..count {
            let len = cursor.u16("a path's length")?;
            let path = std::str::from_utf8(cursor.take(len.into(), "a path")?)
                .map_err(|_| PackError("a path is not UTF-8".to_string()))?;
            let size = cursor.u32("a file's size")?;
            if key(Path::new(path)).as_deref() != Some(path) || path.is_empty() {
                return Err(PackError(format!("{path:?} is not a path under assets/")));
            }
            index.push((path, size as usize));
        }
        let mut files = BTreeMap::new();
        let mut start = cursor.at;
        for (path, size) in index {
            let end = start
                .checked_add(size)
                .filter(|end| *end <= bytes.len())
                .ok_or_else(|| PackError(format!("it ends inside {path}")))?;
            if files.insert(path.to_string(), start..end).is_some() {
                return Err(PackError(format!("{path} is in it twice")));
            }
            start = end;
        }
        if start != bytes.len() {
            return Err(PackError(format!(
                "{} bytes follow its last file",
                bytes.len() - start
            )));
        }
        Ok(AssetPack { bytes, files })
    }

    /// How many files it holds.
    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// The paths of its files under `assets/`, in order.
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.files.keys().map(String::as_str)
    }

    /// The bytes of the file at `path` under `assets/` (`key`).
    pub fn get(&self, path: &Path) -> Option<&'a [u8]> {
        let range = self.files.get(&key(path)?)?;
        Some(&self.bytes[range.clone()])
    }

    /// The bytes of the file at `path`, as `std::fs::read` would fail when it is not there.
    pub fn read(&self, path: &Path) -> io::Result<&'a [u8]> {
        self.get(path).ok_or_else(|| not_found(path))
    }

    pub fn is_file(&self, path: &Path) -> bool {
        key(path).is_some_and(|key| self.files.contains_key(&key))
    }

    /// Whether `path` is a folder of the pack: one that holds a file, at any depth. The root, the
    /// empty path, is one when the pack holds a file.
    pub fn is_dir(&self, path: &Path) -> bool {
        key(path).is_some_and(|key| self.under(&key).next().is_some())
    }

    /// The files and folders in the folder `path`, each as `path` joined with its name, as
    /// `std::fs::read_dir` gives them, in the order of their names.
    pub fn read_dir(&self, path: &Path) -> io::Result<Vec<PathBuf>> {
        let key = key(path).ok_or_else(|| not_found(path))?;
        let mut names: Vec<&str> = self
            .under(&key)
            .filter_map(|rest| rest.split('/').next())
            .collect();
        // A subfolder's files follow each other in the index, though not in its name's place:
        // `a-b/` sorts before `a/` there, `-` before `/`
        names.sort_unstable();
        names.dedup();
        if names.is_empty() {
            return Err(not_found(path));
        }
        Ok(names.into_iter().map(|name| path.join(name)).collect())
    }

    /// The paths of the files under the folder `key`, relative to it.
    fn under<'s>(&'s self, key: &str) -> impl Iterator<Item = &'s str> + 's {
        let prefix = if key.is_empty() {
            String::new()
        } else {
            format!("{key}/")
        };
        self.files
            .range(prefix.clone()..)
            .map_while(move |(path, _)| path.strip_prefix(prefix.as_str()))
    }
}

/// The path of the file at `path` in a pack, under `assets/`: its parts joined by `/`, `.` and the
/// root left out, each `..` taking the part before it away. `None` when it is not UTF-8 or
/// climbs above the root. In a browser the game's assets folder is the pack's root, the empty
/// path, so the paths it builds are those of the pack.
pub fn key(path: &Path) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_str()?),
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::CurDir | Component::RootDir | Component::Prefix(_) => {}
        }
    }
    Some(parts.join("/"))
}

fn not_found(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        format!("{} is not in the asset pack", path.display()),
    )
}

/// The bytes of a pack of `files` (path under `assets/`, bytes), in the order given, as
/// `tools/dev/web-pack.py` writes them: for tests, the packer being that script.
pub fn encode(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend((files.len() as u32).to_le_bytes());
    for (path, bytes) in files {
        out.extend((path.len() as u16).to_le_bytes());
        out.extend(path.as_bytes());
        out.extend((bytes.len() as u32).to_le_bytes());
    }
    for (_, bytes) in files {
        out.extend(*bytes);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        encode(&[
            ("lang/en.ron", b"(english)"),
            ("graphics/title.png", b"\x89PNG"),
            ("graphics/base_textures/blocks/stone.png", b"stone"),
            ("graphics/base_textures/blocks/dirt.png", b""),
            ("graphics/base_textures/items/stick.png", b"stick"),
            ("graphics/base_textures-old/x.png", b"x"),
        ])
    }

    #[test]
    fn every_file_reads_back_its_own_bytes() {
        let bytes = sample();
        let pack = AssetPack::parse(&bytes).unwrap();
        assert_eq!(pack.len(), 6);
        assert_eq!(pack.get(Path::new("lang/en.ron")), Some(&b"(english)"[..]));
        assert_eq!(
            pack.get(Path::new("graphics/title.png")),
            Some(&b"\x89PNG"[..])
        );
        assert_eq!(
            pack.get(Path::new("graphics/base_textures/blocks/dirt.png")),
            Some(&b""[..])
        );
        assert_eq!(
            pack.get(Path::new("graphics/base_textures/items/stick.png")),
            Some(&b"stick"[..])
        );
        let missing = pack.read(Path::new("lang/xx.ron")).unwrap_err();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn paths_the_game_builds_find_the_files_of_the_pack() {
        let bytes = sample();
        let pack = AssetPack::parse(&bytes).unwrap();
        // the assets folder of a browser build is the empty path; `..`, `.` and a leading `/`
        // are resolved as the file system would
        for path in [
            "lang/en.ron",
            "/lang/en.ron",
            "./lang/en.ron",
            "graphics/../lang/en.ron",
            "lang//en.ron",
        ] {
            assert!(pack.is_file(Path::new(path)), "{path}");
        }
        assert!(!pack.is_file(Path::new("../lang/en.ron")));
        assert!(!pack.is_file(Path::new("lang")));
    }

    #[test]
    fn folders_list_their_files_and_subfolders_once_each_in_order() {
        let bytes = sample();
        let pack = AssetPack::parse(&bytes).unwrap();
        let names = |path: &str| -> Vec<String> {
            pack.read_dir(Path::new(path))
                .unwrap()
                .into_iter()
                .map(|path| path.display().to_string())
                .collect()
        };
        assert_eq!(
            names("graphics"),
            [
                "graphics/base_textures",
                "graphics/base_textures-old",
                "graphics/title.png"
            ]
        );
        assert_eq!(
            names("graphics/base_textures/blocks"),
            [
                "graphics/base_textures/blocks/dirt.png",
                "graphics/base_textures/blocks/stone.png"
            ]
        );
        assert_eq!(names(""), ["graphics", "lang"]);
        // a prefix of a folder's name is no folder
        assert!(pack.read_dir(Path::new("graphics/base")).is_err());
        assert!(pack.read_dir(Path::new("graphics/title.png")).is_err());
        assert!(pack.is_dir(Path::new("graphics/base_textures")));
        assert!(pack.is_dir(Path::new("")));
        assert!(!pack.is_dir(Path::new("graphics/title.png")));
        assert!(!pack.is_dir(Path::new("graph")));
    }

    #[test]
    fn a_pack_cut_short_or_with_bytes_past_its_files_is_refused() {
        let bytes = sample();
        for len in 0..bytes.len() {
            assert!(AssetPack::parse(&bytes[..len]).is_err(), "cut at {len}");
        }
        let mut longer = bytes.clone();
        longer.push(0);
        assert!(AssetPack::parse(&longer).is_err());
    }

    #[test]
    fn a_pack_with_another_magic_or_a_bad_path_is_refused() {
        let mut other = sample();
        other[7] = b'9';
        assert!(AssetPack::parse(&other).is_err());
        for path in ["../x", "a/../b", "/a", "a//b", "a/", "./a", ""] {
            let bytes = encode(&[(path, b"x")]);
            assert!(AssetPack::parse(&bytes).is_err(), "{path:?}");
        }
        let twice = encode(&[("a", b"1"), ("a", b"2")]);
        assert!(AssetPack::parse(&twice).is_err());
    }

    #[test]
    fn an_empty_pack_holds_nothing() {
        let bytes = encode(&[]);
        let pack = AssetPack::parse(&bytes).unwrap();
        assert!(pack.is_empty());
        assert!(!pack.is_dir(Path::new("")));
        assert!(pack.read_dir(Path::new("")).is_err());
    }
}
