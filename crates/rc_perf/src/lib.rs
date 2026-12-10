//! The performance report without the game it measures: the clocks of the frames and of the
//! systems (`timing`, `systems`, `render_trace`), the last minutes kept (`recorder`, `log`), their
//! words and their files (`report`, `report_file`), and what telemetry sends of them
//! (`telemetry`). The client reads its world into the recorder, asks for the reports and talks to
//! the hub (`client/src/perf_report/`); nothing here knows the client nor `shared`.

// The long `json!` objects of the report overflow the default limit
#![recursion_limit = "256"]

pub mod log;
pub mod minimap;
pub mod recorder;
pub mod render_trace;
pub mod report;
pub mod report_file;
pub mod surface_modes;
pub mod systems;
pub mod telemetry;
pub mod timing;
