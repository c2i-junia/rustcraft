//! The game's data folder, written out of the asset pack the APK carries.
//!
//! `tools/dev/android.sh` puts the pack in the APK's assets as `assets-<hash>.pack`, named after
//! a hash of its bytes. At each start the name is compared to the one written beside the data
//! folder the last time: the same pack is not written again, another (an update of the app) is
//! written whole into a fresh folder that then takes the old one's place, so that a start killed
//! halfway leaves no folder half old and half new behind.

use std::ffi::CString;
use std::io::{self, Read};
use std::path::Path;

use bevy::android::android_activity::AndroidApp;
use shared::web_files::AssetPack;

/// The data folder in the app's files, which the game reads as `bin/../data`.
const DATA: &str = "data";
/// The folder the pack is written to before it takes the data folder's place.
const FRESH: &str = "data.new";
/// The name of the pack the data folder was written from, beside it.
const STAMP: &str = "data.pack-name";

/// Writes the APK's asset pack into `<files>/data` unless that folder holds it already.
pub fn unpack(app: &AndroidApp, files: &Path) -> io::Result<()> {
    let name = pack_name(app)?;
    let stamp = files.join(STAMP);
    if std::fs::read_to_string(&stamp).is_ok_and(|written| written == name)
        && files.join(DATA).is_dir()
    {
        return Ok(());
    }
    let started = std::time::Instant::now();
    let bytes = read_asset(app, &name)?;
    let pack = AssetPack::parse(&bytes).map_err(|err| io::Error::other(err.to_string()))?;

    let fresh = files.join(FRESH);
    if fresh.exists() {
        std::fs::remove_dir_all(&fresh)?;
    }
    for path in pack.paths() {
        let to = fresh.join(path);
        if let Some(folder) = to.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(&to, pack.read(Path::new(path))?)?;
    }
    let data = files.join(DATA);
    if data.exists() {
        std::fs::remove_dir_all(&data)?;
    }
    std::fs::rename(&fresh, &data)?;
    std::fs::write(&stamp, &name)?;
    // before Bevy's log: stderr goes to logcat (`RustStdoutStderr`)
    eprintln!(
        "rustcraft: {} files of {name} written to {} in {:.1} s",
        pack.len(),
        data.display(),
        started.elapsed().as_secs_f32()
    );
    Ok(())
}

/// The name of the asset pack among the APK's assets.
fn pack_name(app: &AndroidApp) -> io::Result<String> {
    let root = CString::default();
    app.asset_manager()
        .open_dir(&root)
        .into_iter()
        .flatten()
        .filter_map(|name| name.into_string().ok())
        .find(|name| name.starts_with("assets-") && name.ends_with(".pack"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no asset pack in the APK"))
}

fn read_asset(app: &AndroidApp, name: &str) -> io::Result<Vec<u8>> {
    let path = CString::new(name).map_err(io::Error::other)?;
    let mut asset = app
        .asset_manager()
        .open(&path)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, name.to_string()))?;
    let mut bytes = Vec::with_capacity(asset.length());
    asset.read_to_end(&mut bytes)?;
    Ok(bytes)
}
