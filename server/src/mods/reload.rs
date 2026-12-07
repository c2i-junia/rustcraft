//! The reload of the mods (`docs/design/wasm-mods.md`, 10): a `gameplay.wasm` saved again, or
//! `/reload`, puts a new instance in place of the running one, with its state, at a tick
//! boundary. The states are also kept with the world, in `<world>/mods/<pack>.state`. A
//! `worldgen.wasm` saved again, or added, is used by the chunks generated from then on.

use std::path::{Path, PathBuf};
use std::time::Instant;

use bevy::prelude::*;

use super::runtime::{source_hash, Runtime, Terrain};
use super::{floor_of, pack_folders, ModLimits, Mods, Notice, WorldgenMods};
use crate::content::{ContentFiles, ModsDue};
use crate::world::data::ServerWorldMap;
use crate::world::format::write_atomically;

/// The folder of a world that holds the state of each pack, as `<pack>.state`.
pub const STATES_DIR: &str = "mods";

/// The file of `STATES_DIR` that remembers the lowest floor the world ever had
/// (`Mods::lowest_floor`).
const FLOOR_FILE: &str = "floor.ron";

impl Mods {
    /// Loads again the mod of every pack of the folder of packs, as `/reload` asks: a pack
    /// whose `gameplay.wasm` changed, or whose mod was disabled, or that the server did not
    /// run. Everyone is told `Mod <pack> reloaded`; a pack that cannot be keeps its running
    /// instance, and the operators are told why. A pack whose `gameplay.wasm` is gone is
    /// unloaded. The same goes for the worldgen mods of the generator, but that a
    /// `worldgen.wasm` gone leaves its mod.
    pub fn reload_all(&mut self, world_map: &mut ServerWorldMap) {
        self.reload(world_map, true);
    }

    /// Loads again the mods as `reload_all` does, once a `.wasm` was saved: a disabled mod
    /// starts again only when its own `.wasm` changed.
    pub fn reload_saved(&mut self, world_map: &mut ServerWorldMap) {
        self.reload(world_map, false);
    }

    /// `reload_all` when `restart_disabled`, else `reload_saved`.
    fn reload(&mut self, world_map: &mut ServerWorldMap, restart_disabled: bool) {
        let folders: Vec<(String, PathBuf)> = self
            .folders()
            .into_iter()
            .filter(|(_, dir)| dir.join("gameplay.wasm").is_file())
            .collect();
        self.packs.retain(|pack| {
            let kept = folders.iter().any(|(name, _)| *name == pack.name);
            if !kept {
                info!("Mod {} unloaded: its gameplay.wasm is gone", pack.name);
            }
            kept
        });
        for (name, dir) in folders {
            match self.reload_pack(&name, &dir, world_map, restart_disabled) {
                Ok(false) => {}
                Ok(true) => {
                    info!("Mod {name} reloaded");
                    self.notices.push(Notice {
                        text: format!("Mod {name} reloaded"),
                        operators_only: false,
                    });
                }
                Err(reason) => self.notices.push(Notice::operators(format!(
                    "Mod {name} not reloaded: {reason}"
                ))),
            }
        }
        self.reload_worldgen(world_map, restart_disabled);
    }

    /// Replaces each worldgen mod of the generator whose `worldgen.wasm` changed, or that the
    /// generator did not have, or that was disabled when `restart_disabled`; then keeps their
    /// sky wells, and sets the floor of `world_map` to their regions. The players connected
    /// keep the wells they were sent.
    fn reload_worldgen(&mut self, world_map: &mut ServerWorldMap, restart_disabled: bool) {
        let Some(worldgen) = self.worldgen.clone() else {
            return;
        };
        for (name, wasm) in self.worldgen_files() {
            let Ok(bytes) = std::fs::read(&wasm) else {
                continue;
            };
            if !worldgen.is_stale(&name, source_hash(&bytes), restart_disabled) {
                continue;
            }
            match worldgen.replace(&name, &wasm) {
                Ok(()) => {
                    info!("Mod {name}: its worldgen reloaded");
                    let text = format!("Mod {name} reloaded");
                    // told once, when its gameplay mod reloaded too
                    if !self.notices.iter().any(|notice| notice.text == text) {
                        self.notices.push(Notice {
                            text,
                            operators_only: false,
                        });
                    }
                }
                Err(reason) => self.notices.push(Notice::operators(format!(
                    "Mod {name} not reloaded: {reason}"
                ))),
            }
        }
        self.sky_wells = worldgen.sky_wells();
        world_map
            .chunks
            .set_wells(shared::world::WellColumns::of(&self.sky_wells));
        world_map
            .chunks
            .set_zones(shared::world::sky_wells::zones_of(&self.sky_wells));
        let bottom = world_map.chunks.underground().bottom();
        let floor = self.lowest_floor(floor_of(&worldgen, bottom), bottom);
        world_map.chunks.set_floor(floor);
    }

    /// Puts a new instance of the `gameplay.wasm` of the pack `name` in `dir` in place of the
    /// running one: it is compiled and instantiated, its `init` runs, the state of the running
    /// one (`save-state`) is handed to it (`load-state`), then it takes its place. A disabled
    /// mod starts from `init`, without its state; a pack the server did not run gets the state
    /// the world kept. Returns whether it was put in place: not when the running instance is
    /// of the same file, nor a disabled one of the same file unless `restart_disabled`. On a
    /// failure, the running instance stays, untouched, unless its `save-state` failed, which
    /// disabled it.
    fn reload_pack(
        &mut self,
        name: &str,
        dir: &Path,
        world_map: &mut ServerWorldMap,
        restart_disabled: bool,
    ) -> Result<bool, String> {
        let old = self.packs.iter().position(|pack| pack.name == name);
        if let Some(old) = old.map(|at| &self.packs[at]) {
            let bytes = std::fs::read(dir.join("gameplay.wasm")).ok();
            let restart = old.disabled && restart_disabled;
            if !restart && bytes.as_deref().map(source_hash) == Some(old.source) {
                return Ok(false);
            }
        }
        let mut new = self.new_pack(name, dir)?;
        let state = match old {
            Some(at) if self.packs[at].disabled => None,
            Some(at) => Some(self.packs[at].save_state(world_map)?),
            None => self.saved_state(name)?,
        };
        if let Some(state) = state {
            if let Some(warning) = new.load_state(world_map, &state)? {
                self.notices.push(warning_notice(name, warning));
            }
        }
        self.put_pack(new);
        Ok(true)
    }

    /// The state of every mod that runs (`save-state`), by pack, for the save of the world. A
    /// state that cannot be had is left out, so that the one saved before stays on disk: a mod
    /// whose call failed is disabled, and the operators are told; a state too large is told.
    pub fn save_states(&mut self, world_map: &mut ServerWorldMap) -> Vec<(String, Vec<u8>)> {
        let mut states = Vec::new();
        for pack in self.packs.iter_mut().filter(|pack| !pack.disabled) {
            match pack.save_state(world_map) {
                Ok(state) => states.push((pack.name.clone(), state)),
                // told by its disabling
                Err(_) if pack.disabled => {}
                Err(reason) => {
                    let text = format!("Mod {}: its state is not saved: {reason}", pack.name);
                    pack.notices.push(Notice::operators(text));
                }
            }
        }
        states
    }

    /// Hands every mod the state the world `world_dir` kept for its pack, if any, when the
    /// server starts. A mod whose state cannot be read, or is refused, is disabled, so that the
    /// next save does not write its state over the one kept.
    pub fn load_states(&mut self, world_dir: &Path, world_map: &mut ServerWorldMap) {
        self.world_dir = Some(world_dir.to_path_buf());
        for at in 0..self.packs.len() {
            let name = self.packs[at].name.clone();
            let state = match self.saved_state(&name) {
                Ok(Some(state)) => state,
                Ok(None) => continue,
                Err(reason) => {
                    self.packs[at].disable(&reason);
                    continue;
                }
            };
            match self.packs[at].load_state(world_map, &state) {
                Ok(None) => {}
                Ok(Some(warning)) => self.notices.push(warning_notice(&name, warning)),
                Err(reason) => self.packs[at].disable(&reason),
            }
        }
    }

    /// `floor`, the floor of the world whose engine's bottom is `bottom` by the worldgens that
    /// loaded, or the lowest floor the world `load_states` named ever had when it is lower. A
    /// floor under both is remembered in `<world>/mods/floor.ron`, so that a worldgen that
    /// fails to load, or a world started without its pack, does not raise the floor over the
    /// players and the items kept below it. A world that never had a floor under its bottom
    /// keeps no file. `floor` itself without a world.
    pub fn lowest_floor(&self, floor: i32, bottom: i32) -> i32 {
        let Some(world_dir) = &self.world_dir else {
            return floor;
        };
        let path = world_dir.join(STATES_DIR).join(FLOOR_FILE);
        let remembered = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| text.trim().parse::<i32>().ok());
        let lowest = remembered.unwrap_or(bottom);
        if lowest <= floor {
            return lowest;
        }
        let written = std::fs::create_dir_all(path.parent().expect("in STATES_DIR"))
            .and_then(|()| write_atomically(&path, floor.to_string().as_bytes()));
        if let Err(err) = written {
            warn!("Could not remember the floor in {}: {err}", path.display());
        }
        floor
    }

    /// The state the world keeps for the pack `name`, if it keeps one.
    fn saved_state(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        let Some(world_dir) = &self.world_dir else {
            return Ok(None);
        };
        let path = world_dir.join(STATES_DIR).join(format!("{name}.state"));
        match std::fs::read(&path) {
            Ok(state) => Ok(Some(state)),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(format!("cannot read {}: {err}", path.display())),
        }
    }
}

/// What the mod of `pack` warned of while it took a state: the state it dropped.
fn warning_notice(pack: &str, warning: String) -> Notice {
    // the log already has it, from the mod
    Notice {
        text: format!("Mod {pack}: {warning}"),
        operators_only: true,
    }
}

/// Loads the mods again once they are due: a `.wasm` of the content folder was saved and
/// settled (`reload_saved`), or `/reload` asked (`reload_all`). Runs in `ServerSet::Receive`, after `reload_content_system`,
/// so that the mods find the names of the content it installed.
pub fn reload_mods_system(
    files: Option<ResMut<ContentFiles>>,
    mut mods: ResMut<Mods>,
    mut world_map: ResMut<ServerWorldMap>,
) {
    let Some(mut files) = files else {
        return;
    };
    match files.take_mods_due(Instant::now()) {
        Some(ModsDue::Asked) => mods.reload_all(&mut world_map),
        Some(ModsDue::Saved) => mods.reload_saved(&mut world_map),
        None => {}
    }
}

/// `--check-content`: loads the mods of every pack of `packs_dir`, its `gameplay.wasm` and its
/// `worldgen.wasm`, and runs their `init`, against the content of the process; a worldgen mod
/// reads the ground of the default world of the seed 0. The first that fails, as
/// `mod <pack>: <reason>`. A pack that is not built is left out.
pub fn check(packs_dir: &Path) -> Result<(), String> {
    let limits = ModLimits::default();
    let mut mods = Mods::start(None, limits);
    let mut worldgen_files = Vec::new();
    for (name, dir) in pack_folders(packs_dir) {
        if dir.join("gameplay.wasm").is_file() {
            mods.load_pack(&name, &dir)
                .map_err(|reason| format!("mod {name}: {reason}"))?;
        }
        if dir.join("worldgen.wasm").is_file() {
            worldgen_files.push((name, dir.join("worldgen.wasm")));
        }
    }
    if !worldgen_files.is_empty() {
        let runtime = Runtime::new()?;
        let bottom = shared::world::WorldGenSettings::default()
            .underground()
            .bottom();
        let terrain = std::sync::Arc::new(shared::world::TerrainNoises::new(0));
        let reserved = Terrain::of_seed(0, &shared::world::WorldGenSettings::default())
            .reserved()
            .to_vec();
        let worldgen = WorldgenMods::new(&runtime, terrain, 0, bottom, reserved, &limits);
        for (name, wasm) in &worldgen_files {
            worldgen
                .replace(name, wasm)
                .map_err(|reason| format!("mod {name}: {reason}"))?;
        }
    }
    Ok(())
}
