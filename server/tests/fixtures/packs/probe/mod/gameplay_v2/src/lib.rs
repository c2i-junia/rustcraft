//! A second build of the probe, which a test puts in place of `gameplay.wasm` to reload it.

rustcraft_modapi::gameplay!(probe_core::Probe<2>);
