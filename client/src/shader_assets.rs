//! The shaders of the game are loaded from the `embedded://` asset source, so that a release needs
//! no file next to it while a build with the `dev` feature (Bevy's `embedded_watcher`) reloads a
//! shader when its file is saved. A release, a page and Android embed them in the binary; a native
//! `dev` build (`dev` and `play` profiles) reads them from the sources at start-up instead, so that
//! an edit of a shader rebuilds nothing.

use bevy::asset::AssetPath;
use bevy::shader::ShaderRef;
use std::path::{Path, PathBuf};

/// Embeds the shader at `$path`, relative to the calling file, in the `embedded://` source, as
/// `embedded_asset!` does, but under the name Bevy's `embedded_watcher` looks it up by. A native
/// `dev` build reads the file at start-up (`read_shader`) rather than `include_bytes!` it: cargo
/// would otherwise rebuild the client at each edit of a shader.
///
/// `embedded_asset!` names the file for the watcher by `file!()`, which is relative to the root
/// of the workspace (`client/src/...`), while the watcher names a saved file relative to Bevy's
/// base path, the folder of the client under `cargo run` (`src/...`): the two never meet and no
/// shader would reload.
macro_rules! embed_shader {
    ($app: expr, $path: expr) => {{
        #[cfg(all(
            feature = "dev",
            not(target_arch = "wasm32"),
            not(target_os = "android")
        ))]
        let source = $crate::shader_assets::read_shader(file!(), $path);
        #[cfg(not(all(
            feature = "dev",
            not(target_arch = "wasm32"),
            not(target_os = "android")
        )))]
        let source: &'static [u8] = include_bytes!($path);
        $app.world_mut()
            .resource_mut::<bevy::asset::io::embedded::EmbeddedAssetRegistry>()
            .insert_asset(
                $crate::shader_assets::watched_path(file!(), $path),
                &bevy::asset::embedded_path!($path),
                source,
            );
    }};
}
pub(crate) use embed_shader;

/// Where the `embedded_watcher` finds the shader at `path` next to `source_file` (the `file!()`
/// of the file that embeds it): relative to Bevy's base path when the shader is under it.
pub fn watched_path(source_file: &str, path: &str) -> PathBuf {
    let file = source_path(source_file, path);
    match file.strip_prefix(asset_base_path()) {
        Ok(relative) => relative.to_path_buf(),
        // The game runs away from its sources: there is nothing to watch
        Err(_) => file,
    }
}

/// The file of the shader at `path` next to `source_file` (the `file!()` of the file that embeds
/// it), in the sources the client was built from.
fn source_path(source_file: &str, path: &str) -> PathBuf {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the client is a member of the workspace");
    workspace
        .join(source_file)
        .parent()
        .expect("a source file is in a folder")
        .join(path)
}

/// The shader at `path` next to `source_file`, read from the sources the client was built from: a
/// `dev` build runs where it was built.
#[cfg(all(
    feature = "dev",
    not(target_arch = "wasm32"),
    not(target_os = "android")
))]
pub fn read_shader(source_file: &str, path: &str) -> Vec<u8> {
    let file = source_path(source_file, path);
    std::fs::read(&file).unwrap_or_else(|e| {
        panic!(
            "the shader {} cannot be read ({e}): a build with the `dev` feature reads its shaders from its sources",
            file.display()
        )
    })
}

/// Bevy's base path, the folder its file asset source reads from. A page has no files: its
/// asset source is the asset pack (`web`), whose root is the empty path.
pub fn asset_base_path() -> PathBuf {
    #[cfg(not(target_arch = "wasm32"))]
    return bevy::asset::io::file::FileAssetReader::get_base_path();
    #[cfg(target_arch = "wasm32")]
    PathBuf::new()
}

/// The shader of a material at `path` in the `embedded://` source, as `embedded_path!` names it
/// in the file that embedded it.
pub fn embedded_shader(path: PathBuf) -> ShaderRef {
    ShaderRef::Path(AssetPath::from_path_buf(path).with_source("embedded"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Under `cargo test`, as under `cargo run`, the base path is the folder of the client: the
    /// watcher names a shader from there.
    #[test]
    fn a_shader_is_watched_relative_to_the_folder_of_the_client() {
        assert_eq!(
            watched_path("client/src/world/rendering/materials.rs", "sky.wgsl"),
            Path::new("src/world/rendering/sky.wgsl")
        );
    }

    /// A native `dev` build reads a shader from its sources, as `include_bytes!` would embed it.
    #[cfg(all(
        feature = "dev",
        not(target_arch = "wasm32"),
        not(target_os = "android")
    ))]
    #[test]
    fn a_dev_build_reads_a_shader_from_its_sources() {
        assert_eq!(
            read_shader("client/src/world/rendering/materials.rs", "sky.wgsl"),
            include_bytes!("world/rendering/sky.wgsl")
        );
    }
}
