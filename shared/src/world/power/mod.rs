//! Electricity (`docs/rfcs/electricity.md`): generators, batteries, cables and the machines they
//! run, joined in networks of the electrical blocks that touch. This module is the shared model,
//! pure logic over a `ChunkMap`: what each block is (`kinds`), its numbers (`specs`), the state a
//! device keeps (`cell`), the networks (`net`), their balance each tick (`balance`), what each
//! device does with its share (`devices`) and what each is doing (`status`).

pub mod balance;
pub mod cell;
pub mod devices;
pub mod kinds;
pub mod net;
pub mod specs;
pub mod status;

pub use cell::PowerCell;
pub use devices::{battery_fullness, PowerContext, PowerEffects};
pub use kinds::{cable_reaches, conducts, is_open, state, PowerKind, Role};
pub use net::{Net, NetId, PowerSim, MAX_NET_NODES, MAX_REBUILD_NODES};
pub use specs::{PowerDef, PowerProps};
pub use status::PowerStatus;
