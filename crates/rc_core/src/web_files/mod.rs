//! The data files the game reads itself rather than through Bevy's asset server: the content,
//! the languages, the Codex, the theme, the listings of the textures.
//!
//! On the desktop each function here is its namesake of `std::fs`. A page has no file system:
//! a browser build (`target_arch = "wasm32"`) reads them from the asset pack (`pack`), which the
//! page fetches before the game starts and hands over with `install`. There the game's assets
//! folder is the pack's root, the empty path, and the paths it builds are those of the pack. The
//! client's asset source reads the same pack (`client::web`).

pub mod pack;

pub use pack::{AssetPack, PackError};

use std::io;
use std::path::{Path, PathBuf};

#[cfg(target_arch = "wasm32")]
static PACK: std::sync::OnceLock<AssetPack<'static>> = std::sync::OnceLock::new();

/// Installs the asset pack the page fetched, for the rest of the run: call it once, before the
/// game starts. Fails when the bytes are no pack, or when one is installed already.
#[cfg(target_arch = "wasm32")]
pub fn install(bytes: &'static [u8]) -> Result<(), PackError> {
    let pack = AssetPack::parse(bytes)?;
    PACK.set(pack)
        .map_err(|_| PackError("one is installed already".to_string()))
}

/// The asset pack `install` installed; an empty one before.
#[cfg(target_arch = "wasm32")]
pub fn installed() -> &'static AssetPack<'static> {
    PACK.get_or_init(AssetPack::default)
}

pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    #[cfg(target_arch = "wasm32")]
    return installed().read(path).map(<[u8]>::to_vec);
    #[cfg(not(target_arch = "wasm32"))]
    std::fs::read(path)
}

pub fn read_to_string(path: &Path) -> io::Result<String> {
    String::from_utf8(read(path)?).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
}

/// The paths of the files and folders in the folder `path`, as `std::fs::read_dir` gives them
/// (`path` joined with each name), less those it fails to read.
pub fn read_dir(path: &Path) -> io::Result<Vec<PathBuf>> {
    #[cfg(target_arch = "wasm32")]
    return installed().read_dir(path);
    #[cfg(not(target_arch = "wasm32"))]
    Ok(std::fs::read_dir(path)?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .collect())
}

pub fn is_file(path: &Path) -> bool {
    #[cfg(target_arch = "wasm32")]
    return installed().is_file(path);
    #[cfg(not(target_arch = "wasm32"))]
    path.is_file()
}

pub fn is_dir(path: &Path) -> bool {
    #[cfg(target_arch = "wasm32")]
    return installed().is_dir(path);
    #[cfg(not(target_arch = "wasm32"))]
    path.is_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On the desktop the files are those of the folder, listed as `std::fs::read_dir` lists them.
    #[test]
    fn on_the_desktop_the_files_are_those_of_the_file_system() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join("lang")).unwrap();
        std::fs::write(folder.path().join("lang/en.ron"), "(texts)").unwrap();
        let file = folder.path().join("lang/en.ron");
        assert_eq!(read_to_string(&file).unwrap(), "(texts)");
        assert!(is_file(&file));
        assert!(is_dir(&folder.path().join("lang")));
        assert!(!is_dir(&file));
        assert_eq!(read_dir(&folder.path().join("lang")).unwrap(), [file]);
        let missing = read(&folder.path().join("lang/xx.ron")).unwrap_err();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
    }
}
