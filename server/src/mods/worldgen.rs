//! The worldgen mods (`docs/rfcs/wasm-mods.md`, 7): the `worldgen.wasm` of a pack, a pure
//! component that changes the chunks of its regions once the engine made them. One compiled
//! component per pack is shared; each thread that generates chunks makes its own instance on
//! first use, and makes it again when the pack's component was replaced. A trap disables the
//! pack's worldgen: the chunk stays as the engine made it, and the operators are told once. A
//! call is never cut short: one past `ModLimits::generate_ms` is told once, and goes on.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use bevy::math::{IVec2, IVec3, Vec3Swizzles};
use shared::content::content;
use shared::gravity::Gravity;
use shared::world::crystals::Crystal;
use shared::world::liquid::{Liquid, FALLING_LEVEL};
use shared::world::solar::{self, Belt, Orbit, Planet, Solar};
use shared::world::{
    BlockData, BlockDirection, BlockId, Body, Chunk, DeclaredBody, SkyWell, TerrainNoises, Vault,
    Veil, Zone, ZoneGravity, ZoneLook, SKY_WELL_STEP,
};
use shared::CHUNK_SIZE;
use wasmtime::component::{Component, HasSelf, Linker, ResourceTable};
use wasmtime::{Engine, Store, StoreLimits, StoreLimitsBuilder};
use wasmtime_wasi::{
    Deterministic, HostMonotonicClock, HostWallClock, WasiCtx, WasiCtxBuilder, WasiCtxView,
    WasiView,
};

use super::host::{Spent, AIR};
use super::runtime::rustcraft::modapi::log::Level;
use super::runtime::rustcraft::modapi::types::{BlockPos, Vec3};
use super::runtime::{
    over_budget, reason_of, source_hash, watch, Runtime, SharedImports, Terrain, Ticker,
    STILL_RUNNING_EPOCHS,
};
use super::{ModLimits, Notice};

// The bindings of the world `worldgen`, generated once in their own crate
use rc_modhost::worldgen::{
    Body as WorldgenBody, CellFacing, LiquidLevel, Orbit as WorldgenOrbit, Solar as WorldgenSolar,
    TerrainLook, Vault as WorldgenVault, Way, Worldgen, WorldgenPre,
    ZoneGravity as WorldgenZoneGravity,
};

/// The last id given to a component of a worldgen mod: each is unique in the process, so that
/// an instance a thread keeps is never taken for one of another component, of a reload or of
/// another server.
static LAST_ID: AtomicU64 = AtomicU64::new(0);

/// The most cells of `SKY_WELL_STEP` blocks a sky well has along x and along z: a pack whose
/// regions span more makes none.
const MOST_WELL_CELLS: i32 = 128;
/// The most threads the sky well of a worldgen is sampled on.
const WELL_THREADS: usize = 8;
/// The largest half size of a body a worldgen declares, in blocks; and how far from the origin
/// its centre lies at most along each axis, where a block's place is still exact in an `f32`.
const MOST_BODY_HALF: f32 = 1024.0;
const MOST_BODY_CENTRE: i32 = 1 << 24;

/// The threads the sky well of a worldgen is sampled on, each with an instance of its own.
fn well_threads() -> usize {
    std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .clamp(1, WELL_THREADS)
}

/// The version of the mod API, which every import of the contract names.
const API_VERSION: &str = "0.3.0";

/// An instance of a worldgen mod whose `init` ran, in a store of its own.
type Instance = (Store<WorldgenState>, Worldgen);

thread_local! {
    /// The instances of the worldgen mods this thread made, by pack, with the id of their
    /// component.
    static INSTANCES: RefCell<HashMap<String, (u64, Store<WorldgenState>, Worldgen)>> =
        RefCell::new(HashMap::new());
}

/// The data of the store of a worldgen instance: what its imports reach.
pub(super) struct WorldgenState {
    pack: String,
    terrain: Terrain,
    /// The last error the mod logged during the call: the message of its panic, when it traps.
    last_error: Option<String>,
    /// The lines the mod logged during the call, against `LOG_LINES_PER_TICK`.
    spent: Spent,
    limits: StoreLimits,
    wasi: WasiCtx,
    table: ResourceTable,
}

impl SharedImports for WorldgenState {
    fn pack(&self) -> &str {
        &self.pack
    }

    fn terrain(&mut self) -> &mut Terrain {
        &mut self.terrain
    }

    fn keep_line(&mut self, level: Level, message: String) {
        if level == Level::Error {
            self.last_error = Some(message);
        }
    }

    fn spent(&mut self) -> &mut Spent {
        &mut self.spent
    }
}

impl WasiView for WorldgenState {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

/// The worldgen mod of a pack: its compiled component, ready to instantiate, and its regions.
struct WorldgenPack {
    name: String,
    /// Unique in the process (`LAST_ID`).
    id: u64,
    /// A hash of the `worldgen.wasm` it was made from, which a reload compares.
    source: u64,
    pre: WorldgenPre<WorldgenState>,
    /// The boxes of blocks whose chunks it changes, `min` and `max` included; none is every
    /// chunk.
    regions: Vec<(IVec3, IVec3)>,
    /// Where it lowered the surface, as its `surface` told at load, with its `veil` and its
    /// zones; a well of no cell for a pack with zones that lowered none (`with_zones`), none for
    /// a pack with neither.
    well: Option<SkyWell>,
    /// The vault it declares (`vault`), if a sound one.
    vault: Option<Vault>,
    /// The bodies it declares (`bodies`), the sound ones, in its order.
    bodies: Vec<DeclaredBody>,
    /// The solar system it declares (`solar`), if a sound one.
    solar: Option<Solar>,
    /// Set by a trap: it changes no chunk any more.
    disabled: AtomicBool,
    /// Whether the operators were told a `generate` went over `ModLimits::generate_ms`.
    told_slow: AtomicBool,
    /// Whether the operators were told it gave numbers of no block.
    told_unknown: AtomicBool,
    /// Whether the operators were told it gave a level to a cell of no liquid, or one over a
    /// falling liquid's.
    told_levels: AtomicBool,
    /// Whether the operators were told it logged more lines in a chunk than it may.
    told_lines: AtomicBool,
    /// The instances its load made, the threads of the generation pool taking them rather than
    /// making their own (`instance_ready`): the `init` of the Abyss takes 600 ms.
    spares: Mutex<Vec<Instance>>,
}

impl WorldgenPack {
    /// Whether its regions meet the chunk at `chunk_pos`.
    fn meets(&self, chunk_pos: IVec3) -> bool {
        let min = chunk_pos * CHUNK_SIZE;
        let max = min + IVec3::splat(CHUNK_SIZE - 1);
        self.regions.is_empty()
            || self
                .regions
                .iter()
                .any(|&(low, high)| min.cmple(high).all() && max.cmpge(low).all())
    }
}

/// The worldgen mods of the packs of a world, in the order of the pack names, which change the
/// chunks its generator makes (`WorldGenerator::with_mods`), on any thread.
pub struct WorldgenMods {
    engine: Engine,
    /// Keeps the epoch moving, which logs a call that does not return (`runtime::watch`).
    _ticker: Arc<Ticker>,
    linker: Linker<WorldgenState>,
    /// The ground the mods read: the generator's.
    terrain: Arc<TerrainNoises>,
    seed: u32,
    bottom: i32,
    /// The boxes of what the engine builds once in the world, which the mods read.
    reserved: Vec<(IVec3, IVec3)>,
    limits: ModLimits,
    packs: RwLock<Vec<Arc<WorldgenPack>>>,
    /// What is to be told, from the threads that generate chunks.
    notices: Mutex<Vec<Notice>>,
}

/// Whether the worldgen component `component`, compiled for `engine`, links with the imports of
/// the server and has the exports it calls (`built::check_built`).
pub(super) fn links(engine: &Engine, component: &Component) -> wasmtime::Result<()> {
    let mut linker = Linker::<WorldgenState>::new(engine);
    wasmtime_wasi::p2::add_to_linker_sync(&mut linker)?;
    Worldgen::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state)?;
    WorldgenPre::new(linker.instantiate_pre(component)?)?;
    Ok(())
}

impl WorldgenMods {
    /// Loads the worldgen mod of each of `packs`, a pack name and its `worldgen.wasm`, on the
    /// engine of `runtime`, and asks each its regions (`init`) and its sky well (`surface`). Its
    /// mods read the ground of `terrain`, the noises of the generator of the world of `seed`,
    /// whose lowest height is `bottom` and whose unique structures fill `reserved`. A pack that
    /// cannot be loaded is left out, and told in the notices returned.
    pub fn load(
        runtime: &Runtime,
        packs: &[(String, PathBuf)],
        terrain: Arc<TerrainNoises>,
        seed: u32,
        bottom: i32,
        reserved: Vec<(IVec3, IVec3)>,
        limits: &ModLimits,
    ) -> (Arc<Self>, Vec<Notice>) {
        let mods = Self::new(runtime, terrain, seed, bottom, reserved, limits);
        let mut notices = Vec::new();
        for (name, wasm) in packs {
            if let Err(reason) = mods.replace(name, wasm) {
                notices.push(Notice::operators(format!(
                    "Mod {name} not loaded: {reason}"
                )));
            }
        }
        (Arc::new(mods), notices)
    }

    /// No worldgen mod yet, on the engine of `runtime`, as `load` makes them.
    pub(super) fn new(
        runtime: &Runtime,
        terrain: Arc<TerrainNoises>,
        seed: u32,
        bottom: i32,
        reserved: Vec<(IVec3, IVec3)>,
        limits: &ModLimits,
    ) -> Self {
        let mut linker = Linker::new(&runtime.engine);
        wasmtime_wasi::p2::add_to_linker_sync(&mut linker)
            .and_then(|()| Worldgen::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state))
            .expect("the imports of the worldgen mods link");
        Self {
            engine: runtime.engine.clone(),
            _ticker: runtime.ticker.clone(),
            linker,
            terrain,
            seed,
            bottom,
            reserved,
            limits: *limits,
            packs: RwLock::default(),
            notices: Mutex::default(),
        }
    }

    /// Changes `chunk`, which the engine made at `chunk_pos`, through the mod of each pack
    /// whose regions meet it, in the order of their names: the cells whose number the mod
    /// changed get that block, facing front, or air; the others are left as they were, as is a
    /// cell the mod gave a number of no block, which the operators are told of once.
    pub fn apply(&self, chunk_pos: IVec3, chunk: &mut Chunk) {
        let packs: Vec<Arc<WorldgenPack>> = self
            .packs
            .read()
            .expect("the worldgen mods")
            .iter()
            .filter(|pack| !pack.disabled.load(Ordering::Relaxed) && pack.meets(chunk_pos))
            .cloned()
            .collect();
        for pack in packs {
            self.apply_pack(&pack, chunk_pos, chunk);
        }
    }

    /// Makes this thread's instance of the mod of each pack, which `apply` would make at the
    /// first chunk of its regions: its `init` lays out what the mod builds, a tenth of a second
    /// to most of one (the Abyss), which that chunk, and the frames of a client sharing the
    /// processor, waited for in the middle of a flight. A thread of the generation pool
    /// calls it once the mods are loaded (`simulation::prepare_generation_threads`).
    pub fn prepare_thread(&self) {
        let packs: Vec<Arc<WorldgenPack>> = self
            .packs
            .read()
            .expect("the worldgen mods")
            .iter()
            .filter(|pack| !pack.disabled.load(Ordering::Relaxed))
            .cloned()
            .collect();
        INSTANCES.with_borrow_mut(|instances| {
            for pack in packs {
                self.instance_ready(&pack, instances);
            }
        });
    }

    /// Makes this thread's instance of the mod of `pack` unless it has it, among `instances`.
    /// Says whether it has it then: one that cannot be made disables the mod.
    fn instance_ready(
        &self,
        pack: &WorldgenPack,
        instances: &mut HashMap<String, (u64, Store<WorldgenState>, Worldgen)>,
    ) -> bool {
        if instances
            .get(&pack.name)
            .is_some_and(|(id, ..)| *id == pack.id)
        {
            return true;
        }
        shared::perf_scope!("server.worldgen.mod_instance");
        let spare = pack.spares.lock().expect("the spare instances").pop();
        match spare.map_or_else(|| self.instantiate(pack), Ok) {
            Ok((store, worldgen)) => {
                instances.insert(pack.name.clone(), (pack.id, store, worldgen));
                true
            }
            Err(reason) => {
                instances.remove(&pack.name);
                self.disable(pack, reason);
                false
            }
        }
    }

    /// Changes `chunk` through the mod of `pack`, with this thread's instance of it.
    fn apply_pack(&self, pack: &WorldgenPack, chunk_pos: IVec3, chunk: &mut Chunk) {
        INSTANCES.with_borrow_mut(|instances| {
            if !self.instance_ready(pack, instances) {
                return;
            }
            let (_, store, worldgen) = instances.get_mut(&pack.name).expect("made above");
            let cells = chunk.map_cells(|cell| cell.map_or(AIR, |block| block.id.index() as u16));
            let at = BlockPos {
                x: chunk_pos.x,
                y: chunk_pos.y,
                z: chunk_pos.z,
            };
            store.set_epoch_deadline(STILL_RUNNING_EPOCHS);
            store.data_mut().last_error = None;
            store.data_mut().spent = Spent::default();
            let start = Instant::now();
            let generated = worldgen.call_generate(&mut *store, at, &cells);
            let took = start.elapsed();
            if took > Duration::from_millis(self.limits.generate_ms)
                && !pack.told_slow.swap(true, Ordering::Relaxed)
            {
                self.tell(format!(
                    "Mod {}: its generate took {} ms in chunk {chunk_pos}, over its {} ms",
                    pack.name,
                    took.as_millis(),
                    self.limits.generate_ms
                ));
            }
            let spent = std::mem::take(&mut store.data_mut().spent);
            if let Some(over) = spent.over() {
                if !pack.told_lines.swap(true, Ordering::Relaxed) {
                    self.tell(format!(
                        "Mod {} went past its quota in chunk {chunk_pos}: {over}; the rest was \
                         dropped",
                        pack.name
                    ));
                }
            }
            match generated {
                Ok(None) => {}
                Ok(Some(answer)) => {
                    let unknown = write_back(chunk, &cells, &answer.cells);
                    if unknown > 0 && !pack.told_unknown.swap(true, Ordering::Relaxed) {
                        self.tell(format!(
                            "Mod {}: its generate gave {unknown} numbers of no block in chunk \
                             {chunk_pos}, left as they were",
                            pack.name
                        ));
                    }
                    let wrong = write_levels(chunk, &answer.levels);
                    if wrong > 0 && !pack.told_levels.swap(true, Ordering::Relaxed) {
                        self.tell(format!(
                            "Mod {}: its generate gave {wrong} levels to cells of no liquid, or \
                             over {FALLING_LEVEL}, in chunk {chunk_pos}, left as they were",
                            pack.name
                        ));
                    }
                    write_facings(chunk, &answer.facings);
                }
                Err(err) => {
                    let panic = store.data_mut().last_error.take();
                    // an instance that trapped cannot be entered again
                    instances.remove(&pack.name);
                    let reason = reason_of(&err, panic);
                    self.disable(
                        pack,
                        format!("its generate failed in chunk {chunk_pos}: {reason}"),
                    );
                }
            }
        });
    }

    /// Puts the `worldgen.wasm` `wasm` in place of the worldgen mod of the pack `pack`, or
    /// beside the others: the chunks generated from then on use it, under a new id; the chunks
    /// already made keep what they hold. Returns why it could not, in which case nothing
    /// changed.
    pub fn replace(&self, pack: &str, wasm: &Path) -> Result<(), String> {
        let new = Arc::new(self.compile(pack, wasm)?);
        let mut packs = self.packs.write().expect("the worldgen mods");
        match packs.iter_mut().find(|old| old.name == pack) {
            Some(old) => *old = new,
            None => {
                let at = packs.partition_point(|other| other.name.as_str() < pack);
                packs.insert(at, new);
            }
        }
        Ok(())
    }

    /// Whether the worldgen mod of `pack` is to be loaded again from a `worldgen.wasm` whose
    /// bytes hash to `source`: it changed, or there is none yet, or the mod was disabled and
    /// `restart_disabled`.
    pub(super) fn is_stale(&self, pack: &str, source: u64, restart_disabled: bool) -> bool {
        let packs = self.packs.read().expect("the worldgen mods");
        packs
            .iter()
            .find(|known| known.name == pack)
            .is_none_or(|known| {
                known.source != source
                    || (restart_disabled && known.disabled.load(Ordering::Relaxed))
            })
    }

    /// Whether the worldgen mod of `pack` was disabled.
    pub fn is_disabled(&self, pack: &str) -> bool {
        let packs = self.packs.read().expect("the worldgen mods");
        packs
            .iter()
            .any(|known| known.name == pack && known.disabled.load(Ordering::Relaxed))
    }

    /// The sky well of each pack that lowered a column, in the order of their names.
    pub fn sky_wells(&self) -> Vec<SkyWell> {
        let packs = self.packs.read().expect("the worldgen mods");
        packs.iter().filter_map(|pack| pack.well.clone()).collect()
    }

    /// The vault of the first pack that declares one, in the order of their names.
    pub fn vault(&self) -> Option<Vault> {
        let packs = self.packs.read().expect("the worldgen mods");
        packs.iter().find_map(|pack| pack.vault)
    }

    /// The bodies the packs declare, those of each pack in the order of their names.
    pub fn bodies(&self) -> Vec<DeclaredBody> {
        let packs = self.packs.read().expect("the worldgen mods");
        packs
            .iter()
            .flat_map(|pack| pack.bodies.iter().copied())
            .collect()
    }

    /// The solar system of the first pack that declares one, in the order of their names.
    pub fn solar(&self) -> Option<Solar> {
        let packs = self.packs.read().expect("the worldgen mods");
        packs.iter().find_map(|pack| pack.solar.clone())
    }

    /// The surface of the column `(x, z)` the packs lowered (`well_surface`), or none where it
    /// is the engine's.
    pub fn surface_at(&self, x: i32, z: i32) -> Option<i32> {
        let packs = self.packs.read().expect("the worldgen mods");
        packs
            .iter()
            .filter_map(|pack| pack.well.as_ref()?.surface(x, z))
            .min()
    }

    /// The lowest height of the regions of the packs, none without a region.
    pub fn floor(&self) -> Option<i32> {
        let packs = self.packs.read().expect("the worldgen mods");
        packs
            .iter()
            .flat_map(|pack| &pack.regions)
            .map(|(min, _)| min.y)
            .min()
    }

    /// What is to be told, in the order it happened.
    pub fn take_notices(&self) -> Vec<Notice> {
        std::mem::take(&mut *self.notices.lock().expect("the notices"))
    }

    /// Compiles the `worldgen.wasm` `wasm` of the pack `pack`, and asks its regions of an
    /// instance of it.
    fn compile(&self, pack: &str, wasm: &Path) -> Result<WorldgenPack, String> {
        let bytes =
            std::fs::read(wasm).map_err(|err| format!("cannot read {}: {err}", wasm.display()))?;
        let component = super::runtime::compile(&self.engine, &bytes)
            .map_err(|err| format!("{} is not a component: {err}", wasm.display()))?;
        let pre = self
            .linker
            .instantiate_pre(&component)
            .and_then(WorldgenPre::new)
            .map_err(|err| {
                let err = format!("{err:#}");
                if err.contains(&format!("@{API_VERSION}`")) {
                    // an import of this version that the world `worldgen` lacks
                    format!("it is not a worldgen component: {err}")
                } else {
                    super::built::link_error(pack, &err)
                }
            })?;
        let mut pack = WorldgenPack {
            name: pack.to_string(),
            id: LAST_ID.fetch_add(1, Ordering::Relaxed) + 1,
            source: source_hash(&bytes),
            pre,
            regions: Vec::new(),
            well: None,
            vault: None,
            bodies: Vec::new(),
            solar: None,
            disabled: AtomicBool::new(false),
            told_slow: AtomicBool::new(false),
            told_unknown: AtomicBool::new(false),
            told_levels: AtomicBool::new(false),
            told_lines: AtomicBool::new(false),
            spares: Mutex::default(),
        };
        let start = Instant::now();
        // The instances that sample the sky well with this one are made at the same time, on
        // threads of their own: one after the other, the `init` of the Abyss took 600 ms twice
        let helpers = well_threads() - 1;
        let (main, helpers) = std::thread::scope(|scope| {
            let pack = &pack;
            let helpers: Vec<_> = (0..helpers)
                .map(|_| scope.spawn(move || self.instantiate(pack)))
                .collect();
            let main = self.make_instance(pack).and_then(|(mut store, worldgen)| {
                let regions = worldgen
                    .call_init(&mut store)
                    .map_err(|err| self.init_failure(&err, &mut store))?;
                Ok((store, worldgen, regions))
            });
            let helpers: Vec<Result<Instance, String>> = helpers
                .into_iter()
                .map(|helper| {
                    helper.join().unwrap_or_else(|_| {
                        Err("its worldgen init failed: a thread panicked".to_string())
                    })
                })
                .collect();
            (main, helpers)
        });
        let (store, worldgen, regions) = main?;
        let mut instances = vec![(store, worldgen)];
        for helper in helpers {
            instances.push(helper?);
        }
        pack.regions = regions
            .into_iter()
            .map(|region| {
                let (a, b) = (ivec(region.min), ivec(region.max));
                (a.min(b), a.max(b))
            })
            .collect();
        let mut well = self.sample_well(&pack, &mut instances)?;
        let (store, worldgen) = &mut instances[0];
        if let Some(well) = well.as_mut() {
            store.set_epoch_deadline(STILL_RUNNING_EPOCHS);
            well.veil = ask_veil(worldgen, store)?;
        }
        store.set_epoch_deadline(STILL_RUNNING_EPOCHS);
        let zones = ask_zones(worldgen, store)?;
        pack.well = with_zones(well, zones);
        store.set_epoch_deadline(STILL_RUNNING_EPOCHS);
        pack.vault = match ask_vault(worldgen, store)?.map(vault_of) {
            Some(Ok(vault)) => Some(vault),
            Some(Err(why)) => {
                self.tell(format!("Mod {}: its vault left: {why}", pack.name));
                None
            }
            None => None,
        };
        store.set_epoch_deadline(STILL_RUNNING_EPOCHS);
        for (index, body) in ask_bodies(worldgen, store)?.into_iter().enumerate() {
            match declared_of(body) {
                Ok(body) => pack.bodies.push(body),
                Err(why) => self.tell(format!("Mod {}: its body {index} left: {why}", pack.name)),
            }
        }
        store.set_epoch_deadline(STILL_RUNNING_EPOCHS);
        pack.solar = match ask_solar(worldgen, store)?.map(solar_of) {
            Some(Ok(solar)) => Some(solar),
            Some(Err(why)) => {
                self.tell(format!("Mod {}: its solar system left: {why}", pack.name));
                None
            }
            None => None,
        };
        instances.truncate(crate::world::pool::generation_threads());
        pack.spares = Mutex::new(instances);
        let took = start.elapsed();
        if let Some(over) = over_budget(&pack.name, "worldgen load", took, self.limits.load_ms) {
            self.tell(over);
        }
        Ok(pack)
    }

    /// The sky well of a worldgen whose regions are `regions`: its `surface` at the middle of
    /// each cell of `SKY_WELL_STEP` blocks over the x-z box of the regions, grown to whole cells,
    /// timed with the load of the worldgen (`ModLimits::load_ms`). None without a region, over more than
    /// `MOST_WELL_CELLS` cells along an axis, or where every cell keeps the engine's surface.
    /// The columns of cells are shared out between `instances`, each on a thread of its own.
    fn sample_well(
        &self,
        pack: &WorldgenPack,
        instances: &mut [Instance],
    ) -> Result<Option<SkyWell>, String> {
        let regions = &pack.regions;
        let Some(low) = regions.iter().map(|(min, _)| min.xz()).reduce(IVec2::min) else {
            return Ok(None);
        };
        let high = regions
            .iter()
            .map(|(_, max)| max.xz())
            .fold(low, IVec2::max);
        let step = IVec2::splat(SKY_WELL_STEP);
        let min = low.div_euclid(step) * step;
        let size = high.div_euclid(step) - low.div_euclid(step) + 1;
        if size.cmpgt(IVec2::splat(MOST_WELL_CELLS)).any() {
            return Ok(None);
        }
        // the columns of cells, `x` after `x`, shared out between threads that each have an
        // instance: one after the other, the 4,096 cells of the lobby took 100 ms
        let sample = |xs: std::ops::Range<i32>,
                      worldgen: &Worldgen,
                      store: &mut Store<WorldgenState>|
         -> Result<Vec<i16>, String> {
            store.set_epoch_deadline(STILL_RUNNING_EPOCHS);
            let mut surfaces = Vec::with_capacity(xs.len() * size.y as usize);
            for cx in xs {
                for cz in 0..size.y {
                    let at = min + IVec2::new(cx, cz) * step + SKY_WELL_STEP / 2;
                    let surface =
                        worldgen
                            .call_surface(&mut *store, at.x, at.y)
                            .map_err(|err| {
                                let reason = reason_of(&err, store.data_mut().last_error.take());
                                format!("its worldgen surface failed: {reason}")
                            })?;
                    surfaces.push(surface.map_or(SkyWell::KEEP, |height| {
                        height.clamp(i32::from(i16::MIN), i32::from(SkyWell::KEEP) - 1) as i16
                    }));
                }
            }
            Ok(surfaces)
        };
        let threads = instances.len() as i32;
        let per_thread = (size.x + threads - 1) / threads;
        let parts: Vec<Result<Vec<i16>, String>> = std::thread::scope(|scope| {
            let (first, rest) = instances.split_first_mut().expect("an instance at least");
            let others: Vec<_> = rest
                .iter_mut()
                .zip(1..threads)
                .map(|(instance, part)| {
                    (
                        instance,
                        part * per_thread..((part + 1) * per_thread).min(size.x),
                    )
                })
                .filter(|(_, xs)| !xs.is_empty())
                .map(|((store, worldgen), xs)| scope.spawn(move || sample(xs, worldgen, store)))
                .collect();
            let (store, worldgen) = first;
            let mut parts = vec![sample(0..per_thread.min(size.x), worldgen, store)];
            for other in others {
                parts.push(other.join().unwrap_or_else(|_| {
                    Err("its worldgen surface failed: a thread panicked".to_string())
                }));
            }
            parts
        });
        let mut surfaces = Vec::with_capacity((size.x * size.y) as usize);
        for part in parts {
            surfaces.extend(part?);
        }
        Ok(surfaces
            .iter()
            .any(|&surface| surface != SkyWell::KEEP)
            .then_some(SkyWell {
                min,
                size,
                surfaces,
                veil: None,
                zones: Vec::new(),
            }))
    }

    /// A new instance of the mod of `pack` whose `init` ran, for this thread.
    fn instantiate(&self, pack: &WorldgenPack) -> Result<(Store<WorldgenState>, Worldgen), String> {
        let (mut store, worldgen) = self.make_instance(pack)?;
        worldgen
            .call_init(&mut store)
            .map_err(|err| self.init_failure(&err, &mut store))?;
        Ok((store, worldgen))
    }

    /// A new instance of the mod of `pack`, in a store of its own, before its `init`.
    fn make_instance(
        &self,
        pack: &WorldgenPack,
    ) -> Result<(Store<WorldgenState>, Worldgen), String> {
        let state = WorldgenState {
            pack: pack.name.clone(),
            terrain: Terrain::new(
                self.seed,
                self.terrain.clone(),
                self.bottom,
                self.reserved.clone(),
            ),
            last_error: None,
            spent: Spent::default(),
            limits: StoreLimitsBuilder::new()
                .memory_size(self.limits.worldgen_bytes)
                .trap_on_grow_failure(true)
                .build(),
            wasi: pure_wasi(self.seed),
            table: ResourceTable::new(),
        };
        let mut store = Store::new(&self.engine, state);
        store.limiter(|state| &mut state.limits);
        watch(&mut store, &pack.name);
        let worldgen = pack
            .pre
            .instantiate(&mut store)
            .map_err(|err| format!("its worldgen cannot be instantiated: {err:#}"))?;
        Ok((store, worldgen))
    }

    /// Why the `init` of a worldgen instance failed with `err`.
    fn init_failure(&self, err: &wasmtime::Error, store: &mut Store<WorldgenState>) -> String {
        let reason = reason_of(err, store.data_mut().last_error.take());
        format!("its worldgen init failed: {reason}")
    }

    /// Disables the worldgen mod of `pack`, and tells the operators why, once.
    fn disable(&self, pack: &WorldgenPack, reason: String) {
        if !pack.disabled.swap(true, Ordering::Relaxed) {
            self.tell(format!("Mod {} disabled: {reason}", pack.name));
        }
    }

    fn tell(&self, text: String) {
        let notice = Notice::operators(text);
        self.notices.lock().expect("the notices").push(notice);
    }
}

/// The veil of a worldgen that has a sky well, made one the clients draw (`normalised`).
fn ask_veil(worldgen: &Worldgen, store: &mut Store<WorldgenState>) -> Result<Option<Veil>, String> {
    let veil = worldgen.call_veil(&mut *store).map_err(|err| {
        let reason = reason_of(&err, store.data_mut().last_error.take());
        format!("its worldgen veil failed: {reason}")
    })?;
    Ok(veil.map(|veil| normalised(veil.top, veil.bottom, veil.flock)))
}

/// The sky well of a pack, `well`, with the zones it declares: those of a pack that lowered no
/// column ride in a well of no cell (`SkyWell::of_zones`), so that they reach the clients all
/// the same; none without either.
fn with_zones(well: Option<SkyWell>, zones: Vec<Zone>) -> Option<SkyWell> {
    match well {
        Some(well) => Some(SkyWell { zones, ..well }),
        None if zones.is_empty() => None,
        None => Some(SkyWell::of_zones(zones)),
    }
}

/// The zones of a worldgen (`Zone`), in its order, each with its heights in
/// order.
fn ask_zones(worldgen: &Worldgen, store: &mut Store<WorldgenState>) -> Result<Vec<Zone>, String> {
    let zones = worldgen.call_zones(&mut *store).map_err(|err| {
        let reason = reason_of(&err, store.data_mut().last_error.take());
        format!("its worldgen zones failed: {reason}")
    })?;
    Ok(zones
        .into_iter()
        .map(|zone| Zone {
            centre: IVec2::new(zone.x, zone.z),
            radius: zone.radius,
            bottom: zone.bottom.min(zone.top),
            top: zone.bottom.max(zone.top),
            gravity: zone.gravity.map(zone_gravity_of),
            reach: zone.reach,
            look: zone.look.map(|look| ZoneLook {
                light: ZoneLook::rgb(look.light),
                brightness: if look.brightness.is_finite() {
                    look.brightness.clamp(0.0, 16.0)
                } else {
                    1.0
                },
                above: ZoneLook::rgb(look.above),
                below: ZoneLook::rgb(look.below),
            }),
        })
        .collect())
}

/// The vault of a worldgen, if it declares one.
fn ask_vault(
    worldgen: &Worldgen,
    store: &mut Store<WorldgenState>,
) -> Result<Option<WorldgenVault>, String> {
    worldgen.call_vault(&mut *store).map_err(|err| {
        let reason = reason_of(&err, store.data_mut().last_error.take());
        format!("its worldgen vault failed: {reason}")
    })
}

/// The bodies a worldgen declares, in its order.
fn ask_bodies(
    worldgen: &Worldgen,
    store: &mut Store<WorldgenState>,
) -> Result<Vec<WorldgenBody>, String> {
    worldgen.call_bodies(&mut *store).map_err(|err| {
        let reason = reason_of(&err, store.data_mut().last_error.take());
        format!("its worldgen bodies failed: {reason}")
    })
}

/// The solar system a worldgen declares, if any.
fn ask_solar(
    worldgen: &Worldgen,
    store: &mut Store<WorldgenState>,
) -> Result<Option<WorldgenSolar>, String> {
    worldgen.call_solar(&mut *store).map_err(|err| {
        let reason = reason_of(&err, store.data_mut().last_error.take());
        format!("its worldgen solar failed: {reason}")
    })
}

/// The engine's vault of the mod API's `vault`, or why it is nonsense: its void not above its
/// fade.
fn vault_of(vault: WorldgenVault) -> Result<Vault, String> {
    Vault::new(vault.fade_bottom, vault.void_bottom).ok_or_else(|| {
        format!(
            "its void-bottom {} is not above its fade-bottom {}",
            vault.void_bottom, vault.fade_bottom
        )
    })
}

/// The engine's body of the mod API's `body`, or why it is nonsense: a half size not over 0
/// (or over `MOST_BODY_HALF`), a strength out of `0..=1`, a centre farther than
/// `MOST_BODY_CENTRE` along an axis, or a look of no block.
fn declared_of(body: WorldgenBody) -> Result<DeclaredBody, String> {
    let centre = ivec(body.centre);
    if !(body.half > 0.0 && body.half <= MOST_BODY_HALF) {
        return Err(format!(
            "its half size {} is not over 0 and at most {MOST_BODY_HALF}",
            body.half
        ));
    }
    if !(0.0..=1.0).contains(&body.strength) {
        return Err(format!(
            "its strength {} is not within 0 to 1",
            body.strength
        ));
    }
    if centre.abs().max_element() > MOST_BODY_CENTRE {
        return Err(format!("its centre {centre} is too far"));
    }
    if usize::from(body.look) >= content().blocks.len() {
        return Err(format!("its look {} is no block", body.look));
    }
    Ok(DeclaredBody {
        body: Body {
            centre,
            half: body.half,
            strength: body.strength,
            round: false,
        },
        look: BlockId::from_index(body.look),
    })
}

/// The engine's solar system of the mod API's `solar`, or why it is nonsense: a planet that is
/// no sound body (`declared_of`), or a system that does not hold together (`Solar::check`).
fn solar_of(solar: WorldgenSolar) -> Result<Solar, String> {
    let vec3 = |v: Vec3| bevy::math::Vec3::new(v.x, v.y, v.z);
    let axis = |v: Vec3| {
        vec3(v)
            .try_normalize()
            .ok_or_else(|| "an axis has no length".to_string())
    };
    let orbit = |orbit: WorldgenOrbit| {
        Ok::<_, String>(Orbit {
            radius: orbit.radius,
            axis: axis(orbit.axis)?,
            period: orbit.period,
            phase: orbit.phase,
        })
    };
    let mut planets = Vec::new();
    for planet in solar.planets {
        let told = |why: String| format!("its planet {}: {why}", planet.id);
        let ball = declared_of(WorldgenBody {
            centre: planet.home,
            half: planet.radius,
            strength: planet.strength,
            look: planet.ground,
        })
        .map_err(told)?;
        for look in [planet.patches, planet.poles] {
            if usize::from(look) >= content().blocks.len() {
                return Err(told(format!("its look {look} is no block")));
            }
        }
        planets.push(Planet {
            body: Body {
                round: true,
                ..ball.body
            },
            orbit: orbit(planet.orbit).map_err(told)?,
            air: planet.air,
            ground: ball.look,
            patches: BlockId::from_index(planet.patches),
            poles: BlockId::from_index(planet.poles),
            terrain: match planet.terrain {
                TerrainLook::Craters => solar::Terrain::Craters,
                TerrainLook::Dunes => solar::Terrain::Dunes,
                TerrainLook::Cracks => solar::Terrain::Cracks,
            },
            id: planet.id,
        });
    }
    let belt = match solar.belt {
        Some(belt) => Some(Belt {
            inner: belt.inner,
            outer: belt.outer,
            half_width: belt.half_width,
            axis: axis(belt.axis)?,
        }),
        None => None,
    };
    let system = Solar {
        earth: solar.earth,
        sky: solar.sky,
        ceiling: solar.ceiling,
        centre: vec3(solar.centre),
        edge: solar.edge,
        floor: solar.space_floor,
        planets,
        belt,
    };
    system.check()?;
    Ok(system)
}

/// The engine's gravity of a zone of the mod API.
fn zone_gravity_of(gravity: WorldgenZoneGravity) -> ZoneGravity {
    match gravity {
        WorldgenZoneGravity::Pull(way) => ZoneGravity::Pull(gravity_of(way)),
        WorldgenZoneGravity::Outward => ZoneGravity::Outward,
        WorldgenZoneGravity::Weightless => ZoneGravity::Weightless,
    }
}

/// The gravity that pulls `way`.
fn gravity_of(way: Way) -> Gravity {
    match way {
        Way::Down => Gravity::Down,
        Way::Up => Gravity::Up,
        Way::North => Gravity::North,
        Way::South => Gravity::South,
        Way::East => Gravity::East,
        Way::West => Gravity::West,
    }
}

/// The veil a worldgen asks for, from `top` and `bottom` in either order, with `flock` birds,
/// made one the clients draw: its heights brought into those of a well, its top the higher, at
/// least `Veil::LEAST_DEPTH` over its bottom (the bottom is lowered, so that no cloud rises
/// over the top asked), and at most `Veil::MOST_BIRDS` birds.
fn normalised(top: i32, bottom: i32, flock: u16) -> Veil {
    let height = |y: i32| y.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
    let high = height(top.max(bottom)).max(i16::MIN + Veil::LEAST_DEPTH);
    Veil {
        top: high,
        bottom: height(top.min(bottom)).min(high - Veil::LEAST_DEPTH),
        flock: flock.min(Veil::MOST_BIRDS),
    }
}

/// The WASI of a worldgen instance, whose randomness and clocks are fixed, so that a mod stays
/// a pure function of the seed even through what reads them unasked: `std`'s `HashMap` seeds
/// its hasher from `wasi:random/insecure-seed`. Its random bytes come from `seed`; its clocks
/// stand at 0.
fn pure_wasi(seed: u32) -> WasiCtx {
    let bytes = || Deterministic::new(seed.to_le_bytes().repeat(8));
    WasiCtxBuilder::new()
        .secure_random(bytes())
        .insecure_random(bytes())
        .insecure_random_seed(u128::from(seed))
        .wall_clock(StoppedClock)
        .monotonic_clock(StoppedClock)
        .build()
}

/// A clock that stands at 0.
struct StoppedClock;

impl HostWallClock for StoppedClock {
    fn resolution(&self) -> Duration {
        Duration::from_nanos(1)
    }

    fn now(&self) -> Duration {
        Duration::ZERO
    }
}

impl HostMonotonicClock for StoppedClock {
    fn resolution(&self) -> u64 {
        1
    }

    fn now(&self) -> u64 {
        0
    }
}

fn ivec(pos: BlockPos) -> IVec3 {
    IVec3::new(pos.x, pos.y, pos.z)
}

/// Writes in `chunk` the cells of `answer` whose number is not that of `cells`, the chunk's as
/// it was: the block of the number facing front, or air. Returns how many numbers were of no
/// block, whose cells are left as they were.
fn write_back(chunk: &mut Chunk, cells: &[u16], answer: &[u16]) -> usize {
    let blocks = content().blocks.len();
    let mut unknown = 0;
    for (index, (&old, &new)) in cells.iter().zip(answer).enumerate() {
        if old == new {
            continue;
        }
        let index = index as i32;
        let local = IVec3::new(
            index / (CHUNK_SIZE * CHUNK_SIZE),
            index / CHUNK_SIZE % CHUNK_SIZE,
            index % CHUNK_SIZE,
        );
        if new == AIR {
            chunk.remove(local);
        } else if usize::from(new) < blocks {
            chunk.set(
                local,
                BlockData::new(BlockId::from_index(new), BlockDirection::Front),
            );
        } else {
            unknown += 1;
        }
    }
    unknown
}

/// Has each cell of `facings` face its way: a gravity crystal pulls toward the block that holds
/// it (`Crystal::block`), another block faces the way if it is a side's, and keeps its front
/// for up and down.
fn write_facings(chunk: &mut Chunk, facings: &[CellFacing]) {
    for &CellFacing { cell, facing } in facings {
        let index = i32::from(cell);
        if index >= CHUNK_SIZE.pow(3) {
            continue;
        }
        let local = IVec3::new(
            index / (CHUNK_SIZE * CHUNK_SIZE),
            index / CHUNK_SIZE % CHUNK_SIZE,
            index % CHUNK_SIZE,
        );
        let Some(block) = chunk.get(local).copied() else {
            continue;
        };
        let gravity = gravity_of(facing);
        let faced = if block.id.is_gravity_crystal() {
            Crystal::block(gravity, block.id == BlockId::GravityCrystal)
        } else {
            match BlockDirection::toward(gravity.pull()) {
                Some(direction) => BlockData { direction, ..block },
                None => continue,
            }
        };
        chunk.set(local, faced);
    }
}

/// Gives the liquid of each cell of `levels` its level. Returns how many were of a cell of no
/// liquid, of no cell, or over `FALLING_LEVEL`, left as they were.
fn write_levels(chunk: &mut Chunk, levels: &[LiquidLevel]) -> usize {
    let mut wrong = 0;
    for &LiquidLevel { cell, level } in levels {
        let index = i32::from(cell);
        if index >= CHUNK_SIZE.pow(3) {
            wrong += 1;
            continue;
        }
        let local = IVec3::new(
            index / (CHUNK_SIZE * CHUNK_SIZE),
            index / CHUNK_SIZE % CHUNK_SIZE,
            index % CHUNK_SIZE,
        );
        let liquid = chunk
            .get(local)
            .filter(|block| Liquid::of(block.id).is_some())
            .copied();
        match liquid {
            Some(block) if level <= FALLING_LEVEL => {
                chunk.set(local, BlockData { level, ..block });
            }
            _ => wrong += 1,
        }
    }
    wrong
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_is_given_to_a_liquid_only() {
        use shared::world::liquid::{LAVA, WATER};
        let mut chunk = Chunk::new();
        let at = |x: i32, y: i32, z: i32| IVec3::new(x, y, z);
        let cell = |x: u16, y: u16, z: u16| (x * 16 + y) * 16 + z;
        chunk.set(at(0, 0, 0), WATER.at(0));
        chunk.set(at(1, 0, 0), LAVA.at(0));
        chunk.set(
            at(2, 0, 0),
            BlockData::new(BlockId::Stone, BlockDirection::Front),
        );
        let levels = [
            LiquidLevel {
                cell: cell(0, 0, 0),
                level: FALLING_LEVEL,
            },
            LiquidLevel {
                cell: cell(1, 0, 0),
                level: 4,
            },
            // stone, air, a level over a falling liquid's, a cell past the chunk
            LiquidLevel {
                cell: cell(2, 0, 0),
                level: 1,
            },
            LiquidLevel {
                cell: cell(3, 0, 0),
                level: 1,
            },
            LiquidLevel {
                cell: cell(1, 0, 0),
                level: FALLING_LEVEL + 1,
            },
            LiquidLevel {
                cell: 4096,
                level: 1,
            },
        ];
        assert_eq!(write_levels(&mut chunk, &levels), 4);
        assert_eq!(chunk.get(at(0, 0, 0)), Some(&WATER.at(FALLING_LEVEL)));
        assert_eq!(chunk.get(at(1, 0, 0)), Some(&LAVA.at(4)));
        assert_eq!(chunk.get(at(2, 0, 0)).map(|b| b.level), Some(0));
        assert_eq!(chunk.get(at(3, 0, 0)), None);
    }

    #[test]
    fn the_zones_of_a_pack_reach_the_clients_with_a_sky_well_or_without() {
        use bevy::math::Vec3;
        use shared::gravity::Pull;
        use shared::world::sky_wells::{well_surface, zones_of};
        let zone = Zone {
            centre: IVec2::new(4, -2),
            radius: 20,
            bottom: 0,
            top: 40,
            gravity: Some(ZoneGravity::Weightless),
            reach: false,
            look: None,
        };
        // a pack that lowered no column: its zones ride in a well of no cell
        let wells: Vec<SkyWell> = with_zones(None, vec![zone]).into_iter().collect();
        assert_eq!(zones_of(&wells).all(), &[zone]);
        assert_eq!(well_surface(&wells, 4, -2), None);
        assert_eq!(
            zones_of(&wells).pull(Vec3::new(4.5, 10.0, -1.5), Gravity::East),
            Some(Pull {
                gravity: Gravity::East,
                weight: 0.0
            })
        );
        // a pack with neither has no well
        assert_eq!(with_zones(None, Vec::new()), None);
        // a well keeps its cells, and takes the zones
        let well = SkyWell {
            min: IVec2::ZERO,
            size: IVec2::ONE,
            surfaces: vec![-40],
            veil: None,
            zones: Vec::new(),
        };
        let wells: Vec<SkyWell> = with_zones(Some(well), vec![zone]).into_iter().collect();
        assert_eq!(well_surface(&wells, 1, 1), Some(-40));
        assert_eq!(zones_of(&wells).all(), &[zone]);
    }

    #[test]
    fn a_vault_whose_void_is_not_above_its_fade_is_left() {
        let vault = |fade_bottom, void_bottom| {
            vault_of(WorldgenVault {
                fade_bottom,
                void_bottom,
            })
        };
        assert_eq!(vault(400, 1500), Ok(Vault::new(400, 1500).unwrap()));
        assert!(vault(400, 400).is_err());
        assert!(vault(1500, 400).is_err());
    }

    #[test]
    fn a_body_of_no_size_of_a_strength_out_of_one_or_of_no_block_is_left() {
        let stone = BlockId::Stone.index() as u16;
        let body = |half: f32, strength: f32, look: u16| {
            declared_of(WorldgenBody {
                centre: BlockPos {
                    x: 800,
                    y: 4200,
                    z: -30,
                },
                half,
                strength,
                look,
            })
        };
        let sound = body(192.0, 0.4, stone).expect("a sound body");
        assert_eq!(sound.body.centre, IVec3::new(800, 4200, -30));
        assert_eq!(sound.look, BlockId::Stone);
        assert!(body(8.0, 0.0, stone).is_ok() && body(8.0, 1.0, stone).is_ok());
        for half in [0.0, -4.0, f32::NAN, f32::INFINITY, 1e12] {
            assert!(body(half, 0.4, stone).is_err(), "{half}");
        }
        for strength in [-0.1, 1.5, f32::NAN] {
            assert!(body(8.0, strength, stone).is_err(), "{strength}");
        }
        assert!(body(8.0, 0.4, AIR).is_err());
        let far = declared_of(WorldgenBody {
            centre: BlockPos {
                x: i32::MAX,
                y: 0,
                z: 0,
            },
            half: 8.0,
            strength: 0.4,
            look: stone,
        });
        assert!(far.is_err());
    }

    #[test]
    fn a_veil_is_made_one_the_clients_draw() {
        let veil = |top: i16, bottom: i16, flock: u16| Veil { top, bottom, flock };
        // a sound veil is kept, its heights in either order
        assert_eq!(normalised(-40, -90, 60), veil(-40, -90, 60));
        assert_eq!(normalised(-90, -40, 0), veil(-40, -90, 0));
        // its birds cut to the most
        assert_eq!(normalised(-40, -90, 256), veil(-40, -90, 256));
        assert_eq!(normalised(-40, -90, 257), veil(-40, -90, Veil::MOST_BIRDS));
        assert_eq!(normalised(-40, -90, u16::MAX), veil(-40, -90, 256));
        // a thin or flat veil deepened under its top
        assert_eq!(normalised(-40, -47, 1), veil(-40, -47, 1));
        assert_eq!(normalised(-40, -43, 1), veil(-40, -47, 1));
        assert_eq!(normalised(10, 10, 1), veil(10, 3, 1));
        // heights out of those of a well, at either end
        assert_eq!(
            normalised(i32::MAX, i32::MAX, 1),
            veil(i16::MAX, i16::MAX - 7, 1)
        );
        assert_eq!(
            normalised(i32::MIN, i32::MIN, 1),
            veil(i16::MIN + 7, i16::MIN, 1)
        );
    }
}
