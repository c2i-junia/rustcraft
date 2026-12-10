//! What telemetry sends of a recording: a session's batches (`batch`), taken from a copy of the
//! recorder that another thread keeps (`mirror`), the snapshots of the moments the game struggled
//! (`snapshot`), and the files that wait to be sent (`spool`). The client follows the sessions and
//! sends the spool (`client/src/perf_report/telemetry/`).

pub mod batch;
pub mod mirror;
pub mod snapshot;
pub mod spool;
