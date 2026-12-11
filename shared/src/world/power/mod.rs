//! Electricity (`docs/rfcs/electricity.md`): generators, batteries, cables and the machines they
//! run, joined in networks of the electrical blocks that touch. This module is the shared model,
//! pure logic over a `ChunkMap`: what each block is (`kinds`).

pub mod kinds;

pub use kinds::{cable_reaches, conducts, is_open, state, PowerKind, Role};
