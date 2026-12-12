//! A world's folder as one archive for the cloud: gzip of a header and, for each file under the
//! folder sorted by path, its path relative to the folder (`/` between the parts), its length and
//! its bytes. The same folder always gives the same bytes, so that its SHA-256 tells whether it
//! changed. The game's own file beside the world (`cloud.ron`) is left out.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use sha2::{Digest, Sha256};

use super::local::CLOUD_FILE;

/// The first bytes of an archive once decompressed.
const MAGIC: &[u8; 5] = b"RCW1\n";
/// The longest path of a file in an archive, in bytes.
const MAX_PATH: usize = 1024;

/// The files under `folder`, relative, sorted: what an archive holds. Links are not followed.
fn files(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(relative) = pending.pop() {
        for entry in fs::read_dir(folder.join(&relative))? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = relative.join(entry.file_name());
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() && path != Path::new(CLOUD_FILE) {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

/// The path of a file in an archive: its parts joined by `/`.
fn archive_path(relative: &Path) -> io::Result<String> {
    let parts: Option<Vec<&str>> = relative
        .components()
        .map(|component| match component {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect();
    parts
        .map(|parts| parts.join("/"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "a name that is not UTF-8"))
}

/// The archive of the world in `folder`.
pub fn pack(folder: &Path) -> io::Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(MAGIC)?;
    for relative in files(folder)? {
        let path = archive_path(&relative)?;
        let bytes = fs::read(folder.join(&relative))?;
        encoder.write_all(&(path.len() as u32).to_le_bytes())?;
        encoder.write_all(path.as_bytes())?;
        encoder.write_all(&(bytes.len() as u64).to_le_bytes())?;
        encoder.write_all(&bytes)?;
    }
    encoder.finish()
}

/// The SHA-256 of `archive`, lowercase hex, as the hub tells it.
pub fn fingerprint(archive: &[u8]) -> String {
    hex::encode(Sha256::digest(archive))
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}

/// A path of an archive as a path under the folder it is unpacked in: refused when it would lead
/// out of it, or names the game's own file.
fn safe_path(path: &str) -> io::Result<PathBuf> {
    let mut relative = PathBuf::new();
    for part in path.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.contains(['\\', ':', '\0']) {
            return Err(invalid("a path that leads out of the world"));
        }
        relative.push(part);
    }
    if relative == Path::new(CLOUD_FILE) {
        return Err(invalid("a path that leads out of the world"));
    }
    Ok(relative)
}

/// Writes the world of `archive` to `folder`, which must not exist yet. Nothing is left of a
/// folder that could not be written whole.
pub fn unpack(archive: &[u8], folder: &Path) -> io::Result<()> {
    if folder.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "the folder of the world exists",
        ));
    }
    let written = unpack_into(archive, folder);
    if written.is_err() {
        let _ = fs::remove_dir_all(folder);
    }
    written
}

fn unpack_into(archive: &[u8], folder: &Path) -> io::Result<()> {
    let mut reader = GzDecoder::new(archive);
    let mut magic = [0u8; MAGIC.len()];
    reader.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Err(invalid("not an archive of a world"));
    }
    fs::create_dir_all(folder)?;
    loop {
        let mut length = [0u8; 4];
        match reader.read_exact(&mut length) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(e) => return Err(e),
        }
        let length = u32::from_le_bytes(length) as usize;
        if length == 0 || length > MAX_PATH {
            return Err(invalid("a path too long"));
        }
        let mut path = vec![0u8; length];
        reader.read_exact(&mut path)?;
        let path = String::from_utf8(path).map_err(|_| invalid("a path that is not UTF-8"))?;
        let relative = safe_path(&path)?;
        let mut size = [0u8; 8];
        reader.read_exact(&mut size)?;
        let size = u64::from_le_bytes(size);
        let target = folder.join(relative);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = fs::File::create(&target)?;
        let copied = io::copy(&mut (&mut reader).take(size), &mut file)?;
        if copied != size {
            return Err(invalid("an archive cut short"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(folder: &Path) {
        fs::create_dir_all(folder.join("chunks")).unwrap();
        fs::create_dir_all(folder.join("players")).unwrap();
        fs::write(folder.join("world.ron"), "(seed: 7, time: 100)").unwrap();
        fs::write(folder.join("chunks/0_0_0.region"), vec![3u8; 5000]).unwrap();
        fs::write(folder.join("players/1.ron"), "()").unwrap();
    }

    #[test]
    fn a_world_unpacked_is_the_world_packed() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("a");
        world(&source);
        fs::write(source.join(CLOUD_FILE), "the device's own").unwrap();
        let archive = pack(&source).unwrap();
        let copy = dir.path().join("b");
        unpack(&archive, &copy).unwrap();
        for file in ["world.ron", "chunks/0_0_0.region", "players/1.ron"] {
            assert_eq!(
                fs::read(source.join(file)).unwrap(),
                fs::read(copy.join(file)).unwrap(),
                "{file}"
            );
        }
        assert!(!copy.join(CLOUD_FILE).exists(), "the device's file stays");
        // the same folder gives the same archive
        assert_eq!(fingerprint(&pack(&copy).unwrap()), fingerprint(&archive));
    }

    #[test]
    fn a_change_of_the_world_changes_its_fingerprint_but_not_the_cloud_file() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("w");
        world(&folder);
        let before = fingerprint(&pack(&folder).unwrap());
        fs::write(folder.join(CLOUD_FILE), "anything").unwrap();
        assert_eq!(fingerprint(&pack(&folder).unwrap()), before);
        fs::write(folder.join("players/1.ron"), "(moved)").unwrap();
        assert_ne!(fingerprint(&pack(&folder).unwrap()), before);
    }

    #[test]
    fn an_archive_cannot_write_out_of_its_folder() {
        for path in [
            "../evil",
            "a/../../evil",
            "/etc/evil",
            "a//b",
            "c:\\evil",
            CLOUD_FILE,
        ] {
            assert!(safe_path(path).is_err(), "{path}");
        }
        assert!(safe_path("chunks/0_0_0.region").is_ok());
        // a crafted archive leaves nothing behind
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(MAGIC).unwrap();
        let path = b"../evil";
        encoder
            .write_all(&(path.len() as u32).to_le_bytes())
            .unwrap();
        encoder.write_all(path).unwrap();
        encoder.write_all(&1u64.to_le_bytes()).unwrap();
        encoder.write_all(b"x").unwrap();
        let archive = encoder.finish().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("w");
        assert!(unpack(&archive, &target).is_err());
        assert!(!target.exists());
        assert!(!dir.path().join("evil").exists());
    }

    #[test]
    fn what_is_not_an_archive_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        assert!(unpack(b"plain", &dir.path().join("w")).is_err());
        let existing = dir.path().join("there");
        world(&existing);
        let archive = pack(&existing).unwrap();
        assert!(unpack(&archive, &existing).is_err(), "never over a world");
    }
}
