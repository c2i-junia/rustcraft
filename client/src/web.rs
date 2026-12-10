//! The game in a browser page (`crates/web`, `web/play/README.md`): what differs there.
//!
//! - `IS_WEB`, for the menus and the rest to leave out what a page cannot do (solo worlds, a
//!   server on this computer, folders, quitting).
//! - The assets: Bevy's default asset source reads the asset pack the page fetched
//!   (`shared::web_files`), with the files the game reads itself. The assets folder is the pack's
//!   root, the empty path (`assets_folder`).
//! - The game folder is the empty path too (`game_folder`): its files are entries of the page's
//!   `localStorage` (`storage`).
//! - The arguments of the game, which a page has no command line for: after the `#` of its
//!   address (`play/#--hub http://localhost:8080`), a help for development.
//! - The page around the game (`page`): the pointer lock, the focus, the fullscreen, leaving.

#[cfg(target_arch = "wasm32")]
mod page;

use std::path::{Path, PathBuf};

use bevy::asset::io::{AssetReader, AssetReaderError, PathStream, Reader, SliceReader};
use bevy::tasks::futures_lite::stream;
use shared::web_files::AssetPack;

/// Whether the game runs in a browser page, built for `wasm32`. A page has no files of its own,
/// no server of its own and cannot quit: the menus leave such buttons out.
pub const IS_WEB: bool = cfg!(target_arch = "wasm32");

/// Makes the page fill the screen, or not, through the browser (`page`): the desktop sets the
/// mode of its window instead.
pub fn set_fullscreen(on: bool) {
    #[cfg(target_arch = "wasm32")]
    page::set_fullscreen(on);
    #[cfg(not(target_arch = "wasm32"))]
    let _ = on;
}

/// Loads the page again, the game with it: in a page only.
pub fn reload_page() {
    #[cfg(target_arch = "wasm32")]
    if let Some(window) = web_sys::window() {
        let _ = window.location().reload();
    }
}

/// The assets folder in a browser: the root of the asset pack.
pub fn assets_folder() -> PathBuf {
    PathBuf::new()
}

/// The game folder in a browser: the empty path. Its files are entries of the page's storage,
/// keyed by their path in it (`storage`).
pub fn game_folder() -> PathBuf {
    PathBuf::new()
}

/// Bevy's default asset source in a browser: the files of the asset pack, which the page fetched
/// whole before the game started. No `.meta` files: none is packed.
pub struct PackAssetReader(pub &'static AssetPack<'static>);

impl PackAssetReader {
    fn get(&self, path: &Path) -> Result<&'static [u8], AssetReaderError> {
        self.0
            .get(path)
            .ok_or_else(|| AssetReaderError::NotFound(path.to_path_buf()))
    }
}

impl AssetReader for PackAssetReader {
    async fn read<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        self.get(path).map(SliceReader::new)
    }

    async fn read_meta<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        Err::<SliceReader<'static>, _>(AssetReaderError::NotFound(path.to_path_buf()))
    }

    async fn read_directory<'a>(
        &'a self,
        path: &'a Path,
    ) -> Result<Box<PathStream>, AssetReaderError> {
        let paths = self
            .0
            .read_dir(path)
            .map_err(|_| AssetReaderError::NotFound(path.to_path_buf()))?;
        Ok(Box::new(stream::iter(paths)))
    }

    async fn is_directory<'a>(&'a self, path: &'a Path) -> Result<bool, AssetReaderError> {
        Ok(self.0.is_dir(path))
    }
}

/// Makes the asset pack Bevy's default asset source: before the `AssetPlugin` is added.
#[cfg(target_arch = "wasm32")]
pub fn register_pack_source(app: &mut bevy::app::App) {
    use bevy::asset::io::{AssetSourceBuilder, AssetSourceId};
    use bevy::asset::AssetApp;
    app.register_asset_source(
        AssetSourceId::Default,
        AssetSourceBuilder::new(|| Box::new(PackAssetReader(shared::web_files::installed()))),
    );
}

/// What the game does in a page: tells it when its first frames are drawn, for its loading screen
/// to go (`rustcraftReady` of `web/play/index.html`).
#[cfg(target_arch = "wasm32")]
pub fn plugin(app: &mut bevy::app::App) {
    use bevy::diagnostic::FrameCount;
    use bevy::prelude::*;

    /// The frames drawn before the loading screen goes: those of the start, when the menu's
    /// pipelines are being made and the canvas is still black.
    const FRAMES: u32 = 10;

    fn tell_the_page(frames: Res<FrameCount>, mut told: Local<bool>) {
        if *told || frames.0 < FRAMES {
            return;
        }
        *told = true;
        let ready = js_sys::Reflect::get(&js_sys::global(), &"rustcraftReady".into());
        if let Ok(ready) = ready.and_then(wasm_bindgen::JsCast::dyn_into::<js_sys::Function>) {
            let _ = ready.call0(&wasm_bindgen::JsValue::NULL);
        }
    }
    app.add_systems(Last, (tell_the_page, crate::frame_work::run_slice_system));
    page::plugin(app);
    crate::storage::ask_to_persist();
}

/// The arguments of the game, after the `#` of the page's address, split at the spaces
/// (`%20` in the address): `#--hub%20http://localhost:8080`.
#[cfg(target_arch = "wasm32")]
pub fn args() -> Vec<String> {
    let hash = web_sys::window()
        .and_then(|window| window.location().hash().ok())
        .unwrap_or_default();
    let line = js_sys::decode_uri_component(hash.trim_start_matches('#'))
        .map(String::from)
        .unwrap_or_default();
    std::iter::once("rustcraft".to_string())
        .chain(line.split_whitespace().map(str::to_string))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::io::AssetReaderError;
    use bevy::tasks::{block_on, futures_lite::StreamExt};

    fn pack() -> &'static AssetPack<'static> {
        let bytes = shared::web_files::pack::encode(&[
            ("fonts/a.ttf", b"font"),
            ("graphics/base_textures/blocks/stone.png", b"stone"),
            ("graphics/base_textures/blocks/dirt.png", b"dirt"),
        ]);
        Box::leak(Box::new(
            AssetPack::parse(Box::leak(bytes.into_boxed_slice())).unwrap(),
        ))
    }

    fn read(reader: &PackAssetReader, path: &str) -> Result<Vec<u8>, AssetReaderError> {
        block_on(async {
            let mut bytes = Vec::new();
            let mut file = reader.read(Path::new(path)).await?;
            file.read_to_end(&mut bytes).await?;
            Ok(bytes)
        })
    }

    /// Bevy loads by the paths the game builds from its assets folder, the empty path, and by
    /// those relative to its asset source (the fonts, the sounds): both find the pack's files.
    #[test]
    fn the_asset_source_of_a_page_reads_the_files_of_the_pack() {
        let reader = PackAssetReader(pack());
        assert_eq!(read(&reader, "fonts/a.ttf").unwrap(), b"font");
        let texture = assets_folder().join("graphics/base_textures/blocks/stone.png");
        assert_eq!(read(&reader, texture.to_str().unwrap()).unwrap(), b"stone");
        assert!(matches!(
            read(&reader, "fonts/b.ttf"),
            Err(AssetReaderError::NotFound(_))
        ));
        // no `.meta` file: the page would ask for one per asset
        let meta = block_on(reader.read_meta(Path::new("fonts/a.ttf")));
        assert!(matches!(meta, Err(AssetReaderError::NotFound(_))));
    }

    #[test]
    fn the_asset_source_of_a_page_lists_its_folders() {
        let reader = PackAssetReader(pack());
        let folder = Path::new("graphics/base_textures/blocks");
        let listed: Vec<PathBuf> =
            block_on(async { reader.read_directory(folder).await.unwrap().collect().await });
        assert_eq!(listed, [folder.join("dirt.png"), folder.join("stone.png")]);
        assert!(block_on(reader.is_directory(folder)).unwrap());
        assert!(!block_on(reader.is_directory(&folder.join("dirt.png"))).unwrap());
        assert!(block_on(reader.read_directory(Path::new("sounds"))).is_err());
    }
}
