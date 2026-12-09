//! `rustcraft-probe`: tells the hub how its machine is, read only. It runs on the machine
//! (`deploy/systemd/rustcraft-probe.service`), reads Docker on its socket, `/proc` and the backups
//! folder, asks the project's sites, and serves what it read on a Unix socket that the hub's
//! container mounts ([`api`]). It starts, stops or runs nothing.

pub mod api;
pub mod backups;
pub mod docker;
pub mod host;
pub mod http;
pub mod sites;
