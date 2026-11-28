//! The packs of the tests (`server/tests/fixtures/packs/`), whose mods `just build-mods`
//! builds.

use std::path::{Path, PathBuf};

/// The folder of the packs of the tests.
fn packs() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/packs")
}

/// The file `file` of the test pack `pack`, such as `gameplay.wasm`. Panics when it does not
/// exist: its mods are not built.
pub fn fixture(pack: &str, file: &str) -> PathBuf {
    let path = packs().join(pack).join(file);
    assert!(
        path.is_file(),
        "{} is not built: run just build-mods",
        path.display()
    );
    path
}

/// Copies the test pack `pack` into `content`, a folder of packs: its content files and its
/// `gameplay.wasm`.
pub fn copy_pack(pack: &str, content: &Path) {
    copy_mod(pack, content);
    let to = content.join(pack);
    for entry in std::fs::read_dir(packs().join(pack)).expect("the test pack") {
        let path = entry.expect("a file of the test pack").path();
        if path.extension().is_some_and(|ext| ext == "ron") {
            std::fs::copy(&path, to.join(path.file_name().unwrap())).expect("a copied file");
        }
    }
}

/// Copies the `gameplay.wasm` of the test pack `pack` alone into `content`, a folder of packs:
/// its mod runs, and the content stays the game's.
pub fn copy_mod(pack: &str, content: &Path) {
    let to = content.join(pack);
    std::fs::create_dir_all(&to).expect("a folder for the pack");
    std::fs::copy(fixture(pack, "gameplay.wasm"), to.join("gameplay.wasm"))
        .expect("a copied gameplay.wasm");
}
