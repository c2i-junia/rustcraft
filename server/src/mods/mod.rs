//! The mods of the packs (`docs/design/wasm-mods.md`): the `gameplay.wasm` of each folder of
//! packs, a wasm component the server runs on its own thread, within a budget of time and
//! memory (`ModLimits`). A mod reads and changes the world through its imports
//! (`crates/modapi/wit/modapi.wit`); what it asks of the network is sent once the tick's calls
//! are done (`flush_system`). A mod that traps or runs over its budget is disabled, and the
//! operators are told. A `gameplay.wasm` saved again is loaded in place of the running one,
//! with its state, which is also kept with the world (`reload`).

mod host;
mod reload;
mod runtime;
#[doc(hidden)]
pub mod testing;

use std::path::{Path, PathBuf};
use std::time::Instant;

use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::messages::PlayerId;
use shared::GameServerConfig;

use crate::content::{operators, server_chat};
use crate::init::ServerLobby;
use crate::network::extensions::SendGameMessageExtension;
use crate::network::permissions::Permissions;
use crate::world::data::ServerWorldMap;
use crate::world::weather::send_to_players;
pub use reload::{check, reload_mods_system, STATES_DIR};
pub use runtime::ModLimits;
use runtime::{Outgoing, Pack, Runtime};

/// A line about the mods, for the chat of the operators alone or of every player.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub text: String,
    pub operators_only: bool,
}

impl Notice {
    /// A notice for the operators, also written to the log.
    fn operators(text: String) -> Self {
        warn!("{text}");
        Self {
            text,
            operators_only: true,
        }
    }
}

/// The mods the server runs: the gameplay instance of each pack, in the order of their names.
#[derive(Resource)]
pub struct Mods {
    /// The engine, made with the first pack.
    runtime: Option<Runtime>,
    /// The folder of the packs, read again on a reload.
    packs_dir: Option<PathBuf>,
    /// The folder of the world, whose `mods/` holds the states of the packs, once they were
    /// read from it (`load_states`).
    world_dir: Option<PathBuf>,
    limits: ModLimits,
    packs: Vec<Pack>,
    /// What is to be told and is not a pack's: the packs that could not be loaded.
    notices: Vec<Notice>,
    now: u64,
}

impl Mods {
    /// Loads the mod of every pack of `packs_dir`, a folder of packs, in the order of their
    /// names: each folder with a `gameplay.wasm`. A pack that fails to load, or that has the
    /// sources of a mod (`mod/Cargo.toml`) and no `gameplay.wasm`, is told to the operators.
    /// `None` runs no mod.
    pub fn start(packs_dir: Option<&Path>, limits: ModLimits) -> Self {
        let mut mods = Self {
            runtime: None,
            packs_dir: packs_dir.map(Path::to_path_buf),
            world_dir: None,
            limits,
            packs: Vec::new(),
            notices: Vec::new(),
            now: 0,
        };
        for (name, dir) in packs_dir.map(pack_folders).unwrap_or_default() {
            if dir.join("gameplay.wasm").is_file() {
                match mods.load_pack(&name, &dir) {
                    Ok(()) => info!("Mod {name} loaded"),
                    Err(reason) => mods.notices.push(Notice::operators(format!(
                        "Mod {name} not loaded: {reason}"
                    ))),
                }
            } else if dir.join("mod").join("Cargo.toml").is_file() {
                mods.notices.push(Notice::operators(format!(
                    "Mod {name} is not built: run just build-mods"
                )));
            }
        }
        mods
    }

    /// Loads the `gameplay.wasm` of the pack `name` in `dir` and runs its `init`, in place of
    /// the pack's mod if it had one. Returns why it could not, in which case nothing changed.
    pub fn load_pack(&mut self, name: &str, dir: &Path) -> Result<(), String> {
        let pack = self.new_pack(name, dir)?;
        self.put_pack(pack);
        Ok(())
    }

    /// A new instance of the `gameplay.wasm` of the pack `name` in `dir`, whose `init` ran, as
    /// `load_pack` makes it, not yet in place.
    fn new_pack(&mut self, name: &str, dir: &Path) -> Result<Pack, String> {
        if self.runtime.is_none() {
            self.runtime = Some(Runtime::new()?);
        }
        let runtime = self.runtime.as_ref().expect("made above");
        let taken: Vec<String> = self
            .packs
            .iter()
            .filter(|pack| pack.name != name && !pack.disabled)
            .flat_map(|pack| pack.commands.iter().cloned())
            .collect();
        let mut pack = Pack::load(runtime, name, dir, &self.limits, &taken)?;
        pack.set_now(self.now);
        Ok(pack)
    }

    /// Puts `pack` in place of the instance of the same pack, or beside the others, in the
    /// order of their names.
    fn put_pack(&mut self, pack: Pack) {
        match self.packs.iter_mut().find(|old| old.name == pack.name) {
            Some(old) => *old = pack,
            None => {
                let at = self.packs.partition_point(|other| other.name < pack.name);
                self.packs.insert(at, pack);
            }
        }
    }

    /// Runs the mod command of `line`, a command line without its `/`, for `player`. Returns
    /// the answer, empty when the mod was disabled by the call, or `None` when no mod that
    /// runs has this command.
    pub fn run_command(
        &mut self,
        line: &str,
        player: PlayerId,
        world_map: &mut ServerWorldMap,
    ) -> Option<String> {
        let mut words = line.split_whitespace();
        let name = words.next()?;
        let pack = self
            .packs
            .iter_mut()
            .find(|pack| !pack.disabled && pack.commands.iter().any(|known| known == name))?;
        let args: Vec<String> = words.map(String::from).collect();
        let answer = pack.call(world_map, |gameplay, store| {
            gameplay.call_command(store, name, &args, player)
        });
        Some(match answer {
            Some(Ok(text) | Err(text)) => text,
            None => String::new(),
        })
    }

    /// The names of the commands of the mods that run, in alphabetical order.
    pub fn command_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .packs
            .iter()
            .filter(|pack| !pack.disabled)
            .flat_map(|pack| pack.commands.iter().cloned())
            .collect();
        names.sort();
        names
    }

    /// Whether the mod of `pack` was disabled.
    pub fn is_disabled(&self, pack: &str) -> bool {
        self.packs
            .iter()
            .any(|known| known.name == pack && known.disabled)
    }

    /// What is to be told, in the order it happened.
    pub fn take_notices(&mut self) -> Vec<Notice> {
        let mut notices = std::mem::take(&mut self.notices);
        for pack in &mut self.packs {
            notices.append(&mut pack.notices);
        }
        notices
    }

    /// Sets the server's tick, which the mods read.
    pub(crate) fn set_now(&mut self, now: u64) {
        self.now = now;
        for pack in &mut self.packs {
            pack.set_now(now);
        }
    }

    /// Closes the budget of the tick of every pack.
    fn end_tick(&mut self) {
        let now = Instant::now();
        for pack in &mut self.packs {
            pack.end_tick(now);
        }
    }
}

/// Every folder of `dir`, by name, in the order of their names.
fn pack_folders(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut packs: Vec<(String, PathBuf)> = entries
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.is_dir())
        .filter_map(|path| Some((path.file_name()?.to_str()?.to_string(), path)))
        .collect();
    packs.sort();
    packs
}

/// Sends what the mods asked of the network during the tick, and what is to be told of them:
/// to the operators once one is connected, for those of the start. Then closes the tick's
/// budget. Runs once, at the start of `ServerSet::Broadcast`, after every call of the tick.
pub fn flush_system(
    mut mods: ResMut<Mods>,
    mut server: ResMut<RenetServer>,
    lobby: Res<ServerLobby>,
    (permissions, config, time): (
        Res<Permissions>,
        Res<GameServerConfig>,
        Res<crate::init::ServerTime>,
    ),
) {
    mods.end_tick();
    // the calls of the next tick
    mods.set_now(time.0 + 1);
    let outbox: Vec<Outgoing> = mods.packs.iter_mut().flat_map(Pack::take_outbox).collect();
    for Outgoing::Tell { player, text } in outbox {
        if lobby.players.contains_key(&player) {
            server.send_game_message(player, server_chat(text));
        }
    }
    let told: Vec<PlayerId> = operators(&lobby, &permissions, config.is_solo).collect();
    for notice in mods.take_notices() {
        if !notice.operators_only {
            send_to_players(&mut server, &lobby, server_chat(notice.text));
        } else if told.is_empty() {
            // kept for the first operator who joins
            mods.notices.push(notice);
        } else {
            let message = server_chat(notice.text);
            for &id in &told {
                server.send_game_message(id, message.clone());
            }
        }
    }
}
