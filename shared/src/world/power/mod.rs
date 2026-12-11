//! Electricity (`docs/rfcs/electricity.md`): generators, batteries, cables and the machines they
//! run, joined in networks of the electrical blocks that touch. This module is the shared model,
//! pure logic over a `ChunkMap`: what each block is (`kinds`), its numbers (`specs`), the state a
//! device keeps (`cell`), the networks (`net`), their balance each tick (`balance`), what each
//! device does with its share (`devices`), what the drill digs (`drill`), what the air
//! regenerator makes of its share (`regen`), what each is doing
//! (`status`), and what the multimeter reads of them (`msg`), in the units players read
//! (`units`), the world as the free producers read it: sun, wind and water (`world`), and the
//! overhead lines strung between poles, with the sight a line or an arc needs (`lines`). The
//! grid of each vehicle has networks of its own, which read the world around it (`aboard`).

pub mod aboard;
pub mod balance;
pub mod cell;
pub mod devices;
pub mod drill;
pub mod kinds;
pub mod lines;
pub mod msg;
pub mod net;
pub mod regen;
pub mod specs;
pub mod status;
pub mod units;
pub mod world;

pub use aboard::{step_vehicle, Aboard};
pub use cell::PowerCell;
pub use devices::{battery_fullness, PowerContext, PowerEffects};
pub use drill::Dug;
pub use kinds::{cable_reaches, conducts, is_open, state, use_power_block, PowerKind, Role};
pub use lines::{LineRefusal, PowerLine, PowerLines, LINE_REACH, MAX_LINES_PER_POLE};
pub use msg::{DeviceReading, NetReading, PowerMsg, PowerReading, POWER_FEATURE};
pub use net::{Net, NetId, PowerSim, HOT_ROD_TICKS, MAX_NET_NODES, MAX_REBUILD_NODES};
pub use specs::{PowerDef, PowerProps};
pub use status::PowerStatus;
