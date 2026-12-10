//! The files of the performance reports: the text, its data beside it, the oldest removed.

use std::path::{Path, PathBuf};

use bevy::log::warn;

use crate::report::{self, Recording};

/// How many reports are kept in their folder.
pub(crate) const REPORTS_KEPT: usize = 20;

/// Puts the recording in words into a new file of `folder`, and keeps the last
/// `REPORTS_KEPT` reports there.
pub fn write_file(folder: &Path, recording: &Recording) -> Result<PathBuf, String> {
    let text = report::render(recording);
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let name = recording.written_at.format("%Y-%m-%d_%H-%M-%S");
    let mut path = folder.join(format!("{name}.txt"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{name}_{n}.txt"));
        n += 1;
    }
    rc_core::atomic_write::write_atomically(&path, text.as_bytes(), false)
        .map_err(|e| e.to_string())?;
    // Its data, for the viewer (`just perf-viewer`); the text is the report, so a data file
    // that fails is only logged
    let data = report::json(recording).to_string();
    if let Err(error) = rc_core::atomic_write::write_atomically(
        &path.with_extension("json"),
        data.as_bytes(),
        false,
    ) {
        warn!("performance report: its data for the viewer was not written: {error}");
    }
    prune(folder);
    Ok(path)
}

/// Removes the oldest reports beyond `REPORTS_KEPT`.
pub(crate) fn prune(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let mut reports: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "txt"))
        .collect();
    // named by their date: the oldest first
    reports.sort();
    let extra = reports.len().saturating_sub(REPORTS_KEPT);
    for old in &reports[..extra] {
        let _ = std::fs::remove_file(old);
        let _ = std::fs::remove_file(old.with_extension("json"));
    }
}
