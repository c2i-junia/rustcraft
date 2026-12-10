//! The base of the game's crates, which knows no block, item, player or message: the constants,
//! the folders, the files of a browser page, the clocks of the performance report, the markup of
//! the texts. `shared` gives these modules again under its own name (`shared::paths`).

pub mod atomic_write;
pub mod constants;
pub mod gravity;
pub mod markup;
pub mod park;
pub mod paths;
pub mod perf;
pub mod utils;
pub mod web_files;
