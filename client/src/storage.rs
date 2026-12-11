//! The files the game keeps in its game folder: the settings, the key bindings and the key names,
//! the account, the server list, the name, the skin and the bookmarks.
//!
//! On the desktop they are files, as they always were (`std::fs`). In a browser page, which has
//! no files, each one is an entry of the page's `localStorage` (`page`), under its path in the game
//! folder, which is the empty path there (`web::game_folder`): `account.ron` is the entry
//! `rustcraft:account.ron`. The entries outlive a reload and belong to the page's origin.
//!
//! The functions are those of `std::fs` the game used, with their errors on both: a file never
//! saved is `NotFound`, which the callers take for "nothing saved yet", and one that cannot be
//! read, or that is not what it should be, gives the defaults, as on the desktop. What has no
//! sense in a page (the worlds, the chunk cache, the performance reports and telemetry) still
//! writes files on the desktop only, and is left out of the page.

use std::io;
use std::path::Path;

#[cfg(not(target_arch = "wasm32"))]
pub use desktop::*;
#[cfg(target_arch = "wasm32")]
pub use web::*;

/// The files of the game folder.
#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    use super::*;
    use std::fs;

    /// The text of the file at `path`.
    pub fn read_to_string(path: &Path) -> io::Result<String> {
        fs::read_to_string(path)
    }

    /// Writes `contents` to the file at `path`, as `fs::write`.
    pub fn write(path: &Path, contents: impl AsRef<[u8]>) -> io::Result<()> {
        fs::write(path, contents)
    }

    /// Writes `data` to the file at `path` so that it is never left half written; with
    /// `private`, readable by its owner only (`atomic_write`).
    pub fn write_atomically(path: &Path, data: &[u8], private: bool) -> io::Result<()> {
        rc_core::atomic_write::write_atomically(path, data, private)
    }

    /// Removes the file at `path`: `NotFound` when there is none.
    pub fn remove_file(path: &Path) -> io::Result<()> {
        fs::remove_file(path)
    }

    /// Whether there is something at `path`.
    pub fn exists(path: &Path) -> bool {
        path.exists()
    }

    /// The names of the files in the folder `dir`: none when there is no such folder.
    pub fn files_in(dir: &Path) -> Vec<String> {
        let Ok(entries) = fs::read_dir(dir) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect()
    }

    /// Makes the folder `dir`, and those above it, as `fs::create_dir_all`.
    pub fn create_dir_all(dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)
    }
}

/// The files of the game folder in a page: the entries of its `localStorage`.
#[cfg(target_arch = "wasm32")]
mod web {
    use super::page::{self, Entries};
    use super::*;
    use bevy::log::{info, warn};
    use wasm_bindgen::JsValue;

    /// The `localStorage` of the page.
    struct LocalStorage;

    impl LocalStorage {
        fn storage() -> io::Result<web_sys::Storage> {
            web_sys::window()
                .ok_or_else(|| io::Error::other("no window"))?
                .local_storage()
                .map_err(js_error)?
                .ok_or_else(|| io::Error::other("the page has no localStorage"))
        }
    }

    impl Entries for LocalStorage {
        fn get(&self, key: &str) -> io::Result<Option<String>> {
            Self::storage()?.get_item(key).map_err(js_error)
        }

        fn set(&self, key: &str, value: &str) -> io::Result<()> {
            // full, or refused by the browser's settings
            Self::storage()?.set_item(key, value).map_err(js_error)
        }

        fn remove(&self, key: &str) -> io::Result<()> {
            Self::storage()?.remove_item(key).map_err(js_error)
        }

        fn keys(&self) -> io::Result<Vec<String>> {
            let storage = Self::storage()?;
            let count = storage.length().map_err(js_error)?;
            let mut keys = Vec::new();
            for index in 0..count {
                keys.extend(storage.key(index).map_err(js_error)?);
            }
            Ok(keys)
        }
    }

    fn js_error(error: JsValue) -> io::Error {
        io::Error::other(format!("{error:?}"))
    }

    /// The text of the file at `path`.
    pub fn read_to_string(path: &Path) -> io::Result<String> {
        page::read_to_string(&LocalStorage, path)
    }

    /// Writes `contents` to the file at `path`.
    pub fn write(path: &Path, contents: impl AsRef<[u8]>) -> io::Result<()> {
        page::write(&LocalStorage, path, contents.as_ref())
    }

    /// Writes `data` to the file at `path`: an entry of `localStorage` is never half written,
    /// and only the page's origin reads it.
    pub fn write_atomically(path: &Path, data: &[u8], _private: bool) -> io::Result<()> {
        write(path, data)
    }

    /// Removes the file at `path`: `NotFound` when there is none.
    pub fn remove_file(path: &Path) -> io::Result<()> {
        page::remove_file(&LocalStorage, path)
    }

    /// Whether there is something at `path`.
    pub fn exists(path: &Path) -> bool {
        page::exists(&LocalStorage, path)
    }

    /// The names of the files in the folder `dir`: the entries under its path.
    pub fn files_in(dir: &Path) -> Vec<String> {
        page::files_in(&LocalStorage, dir).unwrap_or_default()
    }

    /// Nothing to make: a page's folders are only the paths of its entries.
    pub fn create_dir_all(_dir: &Path) -> io::Result<()> {
        Ok(())
    }

    /// Asks the browser to keep the page's storage when it runs short of space
    /// (`navigator.storage.persist()`), which it may refuse: the account and the settings would
    /// otherwise be the first to go.
    pub fn ask_to_persist() {
        let Some(window) = web_sys::window() else {
            return;
        };
        let Ok(promise) = window.navigator().storage().persist() else {
            return;
        };
        wasm_bindgen_futures::spawn_local(async move {
            match wasm_bindgen_futures::JsFuture::from(promise).await {
                Ok(granted) if granted.as_bool() == Some(true) => {
                    info!("The browser keeps the game's storage for good")
                }
                Ok(_) => info!("The browser may clear the game's storage when short of space"),
                Err(error) => warn!("Cannot ask the browser to keep the storage: {error:?}"),
            }
        });
    }
}

/// The files of the game folder as entries of a page's storage, keyed by their path: what the
/// page's functions do, over `localStorage` in a page and over a map in the tests.
#[cfg(any(test, target_arch = "wasm32"))]
mod page {
    use super::*;

    /// What a page's storage keeps: text, by key.
    pub(super) trait Entries {
        fn get(&self, key: &str) -> io::Result<Option<String>>;
        fn set(&self, key: &str, value: &str) -> io::Result<()>;
        fn remove(&self, key: &str) -> io::Result<()>;
        fn keys(&self) -> io::Result<Vec<String>>;
    }

    /// The key of the file at `path` of the game folder: its path, with `/` between its parts,
    /// after the game's prefix, which keeps it apart from what other pages of the origin store.
    pub(super) fn key(path: &Path) -> String {
        let parts: Vec<_> = path
            .components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect();
        format!("rustcraft:{}", parts.join("/"))
    }

    pub(super) fn read_to_string(entries: &impl Entries, path: &Path) -> io::Result<String> {
        let key = key(path);
        entries
            .get(&key)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("nothing as {key}")))
    }

    /// Writes text only: the files of the game folder a page keeps are RON.
    pub(super) fn write(entries: &impl Entries, path: &Path, contents: &[u8]) -> io::Result<()> {
        let text = std::str::from_utf8(contents)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        entries.set(&key(path), text)
    }

    pub(super) fn remove_file(entries: &impl Entries, path: &Path) -> io::Result<()> {
        let key = key(path);
        if entries.get(&key)?.is_none() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("nothing as {key}"),
            ));
        }
        entries.remove(&key)
    }

    pub(super) fn exists(entries: &impl Entries, path: &Path) -> bool {
        matches!(entries.get(&key(path)), Ok(Some(_)))
    }

    /// The names of the files in the folder `dir`, not those of the folders in it.
    pub(super) fn files_in(entries: &impl Entries, dir: &Path) -> io::Result<Vec<String>> {
        let prefix = format!("{}/", key(dir));
        Ok(entries
            .keys()?
            .into_iter()
            .filter_map(|key| {
                let name = key.strip_prefix(&prefix)?;
                (!name.is_empty() && !name.contains('/')).then(|| name.to_string())
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::page::{self, Entries};
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::path::PathBuf;

    /// A page's storage, in memory; `broken`, every access fails, as in a page whose browser
    /// refuses it storage.
    #[derive(Default)]
    struct Map {
        entries: RefCell<HashMap<String, String>>,
        broken: bool,
    }

    impl Map {
        fn check(&self) -> io::Result<()> {
            if self.broken {
                return Err(io::Error::other("SecurityError"));
            }
            Ok(())
        }
    }

    impl Entries for Map {
        fn get(&self, key: &str) -> io::Result<Option<String>> {
            self.check()?;
            Ok(self.entries.borrow().get(key).cloned())
        }

        fn set(&self, key: &str, value: &str) -> io::Result<()> {
            self.check()?;
            self.entries.borrow_mut().insert(key.into(), value.into());
            Ok(())
        }

        fn remove(&self, key: &str) -> io::Result<()> {
            self.check()?;
            self.entries.borrow_mut().remove(key);
            Ok(())
        }

        fn keys(&self) -> io::Result<Vec<String>> {
            self.check()?;
            Ok(self.entries.borrow().keys().cloned().collect())
        }
    }

    /// The paths the game builds in a page: the game folder is the empty path there.
    fn in_page(file: &str) -> PathBuf {
        crate::web::game_folder().join(file)
    }

    #[test]
    fn a_page_reads_back_what_it_wrote_and_nothing_else() {
        let map = Map::default();
        let account = in_page("account.ron");

        page::write(&map, &account, b"(username: \"Alex\")").unwrap();
        page::write(&map, &in_page("servers.ron"), b"[]").unwrap();

        assert_eq!(
            page::read_to_string(&map, &account).unwrap(),
            "(username: \"Alex\")"
        );
        assert!(page::exists(&map, &account));
        page::write(&map, &account, b"()").unwrap();
        assert_eq!(page::read_to_string(&map, &account).unwrap(), "()");
        assert_eq!(
            page::read_to_string(&map, &in_page("servers.ron")).unwrap(),
            "[]"
        );
    }

    #[test]
    fn a_file_a_page_never_saved_is_not_found_as_on_the_desktop() {
        let map = Map::default();
        let path = in_page("video.ron");
        assert_eq!(
            page::read_to_string(&map, &path).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        assert!(!page::exists(&map, &path));
        assert_eq!(
            page::remove_file(&map, &path).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("video.ron");
        assert_eq!(
            read_to_string(&file).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        assert_eq!(
            remove_file(&file).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }

    #[test]
    fn a_removed_file_is_gone_on_both() {
        let map = Map::default();
        let path = in_page("account.ron");
        page::write(&map, &path, b"x").unwrap();
        page::remove_file(&map, &path).unwrap();
        assert!(!page::exists(&map, &path));

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("account.ron");
        write_atomically(&file, b"x", true).unwrap();
        assert!(exists(&file));
        remove_file(&file).unwrap();
        assert!(!exists(&file));
    }

    #[test]
    fn a_storage_the_browser_refuses_is_an_error_not_a_missing_file() {
        let map = Map {
            broken: true,
            ..Map::default()
        };
        let path = in_page("keybindings.ron");
        let error = page::read_to_string(&map, &path).unwrap_err();
        assert_ne!(error.kind(), io::ErrorKind::NotFound);
        assert!(page::write(&map, &path, b"()").is_err());
        assert!(!page::exists(&map, &path));
    }

    #[test]
    fn bytes_that_are_not_text_are_refused_and_leave_the_entry() {
        let map = Map::default();
        let path = in_page("player.ron");
        page::write(&map, &path, b"(name: \"Steve\")").unwrap();
        let error = page::write(&map, &path, &[0xff, 0xfe]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(
            page::read_to_string(&map, &path).unwrap(),
            "(name: \"Steve\")"
        );
    }

    #[test]
    fn each_file_of_the_game_folder_has_a_key_of_its_own_under_the_games_prefix() {
        let names = ["account.ron", "servers.ron", "a/b.ron", "a_b.ron"];
        let keys: Vec<String> = names.iter().map(|name| page::key(&in_page(name))).collect();
        for (key, name) in keys.iter().zip(names) {
            assert!(key.starts_with("rustcraft:"), "{key}");
            assert!(key.ends_with(name), "{key}");
        }
        let unique: std::collections::HashSet<_> = keys.iter().collect();
        assert_eq!(unique.len(), keys.len());
    }

    #[test]
    fn a_folder_lists_its_files_and_not_those_beside_or_below_it_on_both() {
        let map = Map::default();
        let folder = in_page("blueprints");
        for file in [
            "blueprints/Tour.ron",
            "blueprints/old/Pont.ron",
            "blueprints.ron",
        ] {
            page::write(&map, &in_page(file), b"()").unwrap();
        }
        assert_eq!(page::files_in(&map, &folder).unwrap(), vec!["Tour.ron"]);
        assert!(page::files_in(&map, &in_page("photos")).unwrap().is_empty());

        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("blueprints");
        assert!(files_in(&folder).is_empty());
        create_dir_all(&folder.join("old")).unwrap();
        write(&folder.join("Tour.ron"), "()").unwrap();
        write(&dir.path().join("blueprints.ron"), "()").unwrap();
        assert_eq!(files_in(&folder), vec!["Tour.ron"]);
    }
}
