//! The probe mod, as the pack's `gameplay.wasm`.

/// What `/probe version` answers.
const PROBE_VERSION: u32 = 1;

rustcraft_modapi::gameplay!(probe_core::Probe<PROBE_VERSION>);
