//! Whether the mods of a pack can run as its sources are today: built, not older than their
//! sources, and made for the mod API of this server. A `.wasm` built before a change of
//! `crates/modapi` or of its WIT either does not load, or loads and does something else; a test
//! that starts a server with it waited for what never came and failed on a timeout, with no word
//! of the mod. The tests check their packs first (`testing::assert_built`), and fail with what
//! this tells and the command that rebuilds the pack.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use wasmtime::Engine;

/// The components of a pack, each built from the crate of its name in `mod/`.
pub const COMPONENTS: [&str; 2] = ["gameplay.wasm", "worldgen.wasm"];

/// The name of the pack in `dir`: its folder's.
fn pack_name(dir: &Path) -> String {
    dir.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| dir.display().to_string())
}

/// `cause`, of the mods of the pack `pack`, with the command that rebuilds them.
pub fn rebuild_message(pack: &str, cause: &str) -> String {
    format!("Mod {pack}: {cause}: run just build-mods {pack}")
}

/// What an error of the linker on a component of `pack` says to a person: a component built
/// for another version of the API is told so, with the command that rebuilds it.
pub(super) fn link_error(pack: &str, err: &str) -> String {
    if err.contains("rustcraft:modapi") {
        format!("built for another version of the mod API: run just build-mods {pack} ({err})")
    } else {
        err.to_string()
    }
}

/// Why the mods of the pack in `dir` cannot run as its sources are today, with the command that
/// rebuilds them; `Ok` when they can. A pack with the sources of a mod (`mod/Cargo.toml`) must
/// have the component of each crate `gameplay` and `worldgen` of `mod/`, each newer than every
/// file of `mod/` and of the crates it reaches by a path (`crates/modapi`,
/// `crates/minigame-kit`...). A pack without them (a release) must have one component at least.
/// Each component must link with the imports of this server and have the exports it calls.
pub fn check_built(dir: &Path) -> Result<(), String> {
    let pack = pack_name(dir);
    let sources = dir.join("mod");
    let has_sources = sources.join("Cargo.toml").is_file();
    let expected: Vec<&str> = COMPONENTS
        .into_iter()
        .filter(|file| {
            if has_sources {
                let krate = file.trim_end_matches(".wasm");
                sources.join(krate).join("Cargo.toml").is_file()
            } else {
                dir.join(file).is_file()
            }
        })
        .collect();
    if expected.is_empty() {
        return Err(rebuild_message(
            &pack,
            &format!("{} has no gameplay.wasm nor worldgen.wasm", dir.display()),
        ));
    }
    for file in &expected {
        check_component(dir, file)?;
    }
    let engine = Engine::new(&super::runtime::engine_config()).map_err(|err| err.to_string())?;
    for file in expected {
        let path = dir.join(file);
        let bytes = std::fs::read(&path)
            .map_err(|err| rebuild_message(&pack, &format!("{}: {err}", path.display())))?;
        let component = super::runtime::compile(&engine, &bytes).map_err(|err| {
            rebuild_message(
                &pack,
                &format!("{} is not a component: {err}", path.display()),
            )
        })?;
        let linked = if file == "gameplay.wasm" {
            super::runtime::links(&engine, &component)
        } else {
            super::worldgen::links(&engine, &component)
        };
        linked.map_err(|err| {
            let cause = link_error(&pack, &format!("{err:#}"));
            if cause.contains("just build-mods") {
                format!("Mod {pack}: {} was {cause}", path.display())
            } else {
                rebuild_message(
                    &pack,
                    &format!("{} does not match this server: {cause}", path.display()),
                )
            }
        })?;
    }
    Ok(())
}

/// Why the component `file` of the pack in `dir` cannot run as the sources of the pack are
/// today: it is missing, or older than one of its sources (`check_built`). Its imports and
/// exports are not checked: a test may build a component for another API on purpose.
///
/// Only a `.wasm` is an output of the build: another file of the pack (its content, a map) is
/// written by hand and kept by git, so its date says nothing of the mod's sources and
/// `just build-mods` would not rewrite it. It only has to be there.
pub fn check_component(dir: &Path, file: &str) -> Result<(), String> {
    let pack = pack_name(dir);
    let path = dir.join(file);
    if path.extension().is_none_or(|ext| ext != "wasm") {
        return if path.is_file() {
            Ok(())
        } else {
            Err(format!("Pack {pack}: {} is missing", path.display()))
        };
    }
    let built = match std::fs::metadata(&path).and_then(|meta| meta.modified()) {
        Ok(built) => built,
        Err(_) => {
            return Err(rebuild_message(
                &pack,
                &format!("{} is not built", path.display()),
            ))
        }
    };
    let sources = dir.join("mod");
    if !sources.join("Cargo.toml").is_file() {
        return Ok(());
    }
    if let Some((source, changed)) = newest_source(&sources) {
        if changed > built {
            return Err(rebuild_message(
                &pack,
                &format!(
                    "{} is older than {}, one of its sources",
                    path.display(),
                    source.display()
                ),
            ));
        }
    }
    Ok(())
}

/// The file changed last of the crates of the workspace `sources` (a pack's `mod/`), and of
/// those they reach by a `path` of a `Cargo.toml`, out of their `target/` and hidden folders.
fn newest_source(sources: &Path) -> Option<(PathBuf, SystemTime)> {
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut crates = vec![sources.to_path_buf()];
    let mut newest: Option<(PathBuf, SystemTime)> = None;
    while let Some(folder) = crates.pop() {
        let Ok(folder) = folder.canonicalize() else {
            continue;
        };
        // a crate inside one walked already, such as a member of the workspace
        if seen.iter().any(|known: &PathBuf| folder.starts_with(known)) {
            continue;
        }
        seen.insert(folder.clone());
        let mut folders = vec![folder];
        while let Some(at) = folders.pop() {
            let Ok(entries) = std::fs::read_dir(&at) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name();
                let name = name.to_string_lossy();
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if meta.is_dir() {
                    if name != "target" && !name.starts_with('.') {
                        folders.push(path);
                    }
                    continue;
                }
                if name == "Cargo.toml" {
                    crates.extend(path_dependencies(&path));
                }
                if let Ok(changed) = meta.modified() {
                    if newest.as_ref().is_none_or(|(_, last)| changed > *last) {
                        newest = Some((path, changed));
                    }
                }
            }
        }
    }
    newest
}

/// The folders of the dependencies that the manifest `manifest` gives by a `path`.
fn path_dependencies(manifest: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(manifest) else {
        return Vec::new();
    };
    let Some(base) = manifest.parent() else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| {
            let (_, rest) = line.split_once("path")?;
            let rest = rest.trim_start().strip_prefix('=')?.trim_start();
            let rest = rest.strip_prefix('"')?;
            let (path, _) = rest.split_once('"')?;
            Some(base.join(path))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::testing::fixture;

    /// A copy of the probe pack's `mod/Cargo.toml` and `gameplay/` crate in a folder named
    /// `pack`, enough for `check_built` to expect a `gameplay.wasm` there.
    fn pack_with_sources(pack: &str) -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(pack);
        std::fs::create_dir_all(dir.join("mod/gameplay/src")).unwrap();
        std::fs::write(dir.join("mod/Cargo.toml"), "[workspace]\n").unwrap();
        std::fs::write(dir.join("mod/gameplay/Cargo.toml"), "[package]\n").unwrap();
        std::fs::write(dir.join("mod/gameplay/src/lib.rs"), "").unwrap();
        (tmp, dir)
    }

    /// Sets the time `file` was changed to `at`.
    fn set_changed(file: &Path, at: SystemTime) {
        std::fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(at)
            .unwrap();
    }

    fn assert_names_the_rebuild(err: &str, pack: &str) {
        assert!(
            err.contains(&format!("just build-mods {pack}")),
            "the error names the pack and the command: {err}"
        );
    }

    #[test]
    fn a_built_pack_of_the_tests_is_accepted() {
        let wasm = fixture("probe", "gameplay.wasm");
        check_built(wasm.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_pack_whose_mod_is_missing_is_refused_with_the_command_that_builds_it() {
        let (_tmp, dir) = pack_with_sources("unbuilt");
        let err = check_built(&dir).unwrap_err();
        assert_names_the_rebuild(&err, "unbuilt");
        assert!(err.contains("gameplay.wasm"), "it names the file: {err}");
    }

    #[test]
    fn a_wasm_that_is_not_a_component_is_refused_with_the_command_that_rebuilds_it() {
        let (_tmp, dir) = pack_with_sources("garbled");
        std::fs::write(dir.join("gameplay.wasm"), b"\0asm, but not quite").unwrap();
        let err = check_built(&dir).unwrap_err();
        assert_names_the_rebuild(&err, "garbled");
        assert!(err.contains("gameplay.wasm"), "it names the file: {err}");
    }

    #[test]
    fn a_mod_built_for_another_api_is_refused_with_the_command_that_rebuilds_it() {
        let (_tmp, dir) = pack_with_sources("outdated");
        std::fs::copy(
            fixture("probe", "gameplay_old_api.wasm"),
            dir.join("gameplay.wasm"),
        )
        .unwrap();
        let err = check_built(&dir).unwrap_err();
        assert_names_the_rebuild(&err, "outdated");
        assert!(err.contains("gameplay.wasm"), "it names the file: {err}");
    }

    #[test]
    fn a_component_with_the_exports_of_the_other_world_is_refused() {
        let (_tmp, dir) = pack_with_sources("swapped");
        // the probe's gameplay put where the worldgen goes
        std::fs::create_dir_all(dir.join("mod/worldgen")).unwrap();
        std::fs::write(dir.join("mod/worldgen/Cargo.toml"), "[package]\n").unwrap();
        for file in COMPONENTS {
            std::fs::copy(fixture("probe", "gameplay.wasm"), dir.join(file)).unwrap();
        }
        let err = check_built(&dir).unwrap_err();
        assert_names_the_rebuild(&err, "swapped");
        assert!(err.contains("worldgen.wasm"), "it names the file: {err}");
    }

    #[test]
    fn a_mod_older_than_its_sources_is_refused_with_the_command_that_rebuilds_it() {
        let (_tmp, dir) = pack_with_sources("stale");
        let wasm = dir.join("gameplay.wasm");
        std::fs::copy(fixture("probe", "gameplay.wasm"), &wasm).unwrap();
        let source = dir.join("mod/gameplay/src/lib.rs");
        let now = SystemTime::now();
        set_changed(&wasm, now - std::time::Duration::from_secs(60));
        set_changed(&source, now);
        let err = check_built(&dir).unwrap_err();
        assert_names_the_rebuild(&err, "stale");
        assert!(err.contains("lib.rs"), "it names the newer source: {err}");

        // built again: accepted
        set_changed(&wasm, now + std::time::Duration::from_secs(1));
        check_built(&dir).unwrap();
    }

    #[test]
    fn a_file_of_the_pack_that_the_build_does_not_make_is_not_checked_against_the_sources() {
        let (_tmp, dir) = pack_with_sources("content");
        let content = dir.join("content.ron");
        std::fs::write(&content, "()").unwrap();
        let now = SystemTime::now();
        set_changed(&content, now - std::time::Duration::from_secs(60));
        set_changed(&dir.join("mod/Cargo.toml"), now);
        check_component(&dir, "content.ron").unwrap();

        let err = check_component(&dir, "absent.ron").unwrap_err();
        assert!(err.contains("absent.ron"), "it names the file: {err}");
        assert!(
            !err.contains("build-mods"),
            "building the mods does not make it: {err}"
        );
    }

    #[test]
    fn a_crate_reached_by_a_path_counts_as_a_source() {
        let (tmp, dir) = pack_with_sources("reached");
        let api = tmp.path().join("api");
        std::fs::create_dir_all(api.join("src")).unwrap();
        std::fs::write(api.join("Cargo.toml"), "[package]\n").unwrap();
        std::fs::write(
            dir.join("mod/gameplay/Cargo.toml"),
            "[package]\n[dependencies]\napi = { path = \"../../../api\" }\n",
        )
        .unwrap();
        let wasm = dir.join("gameplay.wasm");
        std::fs::copy(fixture("probe", "gameplay.wasm"), &wasm).unwrap();
        let now = SystemTime::now();
        for file in [
            dir.join("mod/Cargo.toml"),
            dir.join("mod/gameplay/Cargo.toml"),
            dir.join("mod/gameplay/src/lib.rs"),
            api.join("Cargo.toml"),
        ] {
            set_changed(&file, now - std::time::Duration::from_secs(120));
        }
        set_changed(&wasm, now - std::time::Duration::from_secs(60));
        check_built(&dir).unwrap();

        std::fs::write(api.join("src/lib.rs"), "// changed").unwrap();
        set_changed(&api.join("src/lib.rs"), now);
        let err = check_built(&dir).unwrap_err();
        assert_names_the_rebuild(&err, "reached");
    }
}
