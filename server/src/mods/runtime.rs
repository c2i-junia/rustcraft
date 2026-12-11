//! The engine that runs the mods (`docs/rfcs/wasm-mods.md`, 3 and 10): one `Engine` and the
//! thread that ticks its epoch, and for each pack its `Store` and instance, whose calls are
//! timed against the budget of `ModLimits`. A call is never cut short, whatever it takes: one
//! cut in the middle would leave what it changed half done.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use bevy::platform::cell::SyncCell;
use bevy::prelude::*;
use shared::commands::COMMANDS;
use shared::content::{content, Behaviour};
use shared::messages::LangText;
use shared::world::{
    lair, Biomes, BlockId as Block, ItemId as Item, MobKind as Kind, TerrainNoises,
    WorldGenSettings, WorldRules,
};
use wasmtime::component::{Component, HasSelf, Linker, ResourceTable};
use wasmtime::{Config, Engine, Store, StoreLimits, StoreLimitsBuilder, UpdateDeadline};
use wasmtime_wasi::{WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};

use super::capabilities::PackCapabilities;
use super::host::Spent;
use super::network::NetworkHandle;
use super::Notice;
use crate::network::commands::{parse_command, OPEN_COMMANDS};
use crate::world::data::ServerWorldMap;
use crate::world::generation::WorldGenerator;
use crate::world::saved_map::SavedMap;

// The bindings of the world `gameplay`, generated once in their own crate
pub(crate) use rc_modhost::gameplay::*;

/// How often the epoch of the engine moves on.
const EPOCH_TICK: Duration = Duration::from_millis(1);

/// How long a call of a mod runs before the log says it has not returned, and again each time
/// as long goes by: nothing interrupts it, so a mod that never returns holds its thread, and
/// the log names it.
const STILL_RUNNING_EVERY: Duration = Duration::from_secs(10);
pub(super) const STILL_RUNNING_EPOCHS: u64 =
    (STILL_RUNNING_EVERY.as_millis() / EPOCH_TICK.as_millis()) as u64;

/// The budget of the mods. Each field is a limit of `docs/rfcs/wasm-mods.md`, 10; the tests
/// tighten or loosen them. A time over its budget is told to the operators: the call is never
/// cut, and the pack never disabled for it.
#[derive(Clone, Copy, Debug)]
pub struct ModLimits {
    /// The time the calls to a pack may take in one tick, in milliseconds; past it, the
    /// operators are warned, at most once a minute.
    pub tick_ms: u64,
    /// The time the calls to a pack may take per tick on average, over `AVERAGE_TICKS` ticks, in
    /// milliseconds; past it, the operators are warned, at most once a minute.
    pub average_ms: f64,
    /// The time `init`, `load-state` and `save-state` may take, in milliseconds; past it, the
    /// operators are warned.
    pub load_ms: u64,
    /// The time the worldgen of a pack may take per chunk, in milliseconds; past it, the
    /// operators are warned, once per load of the pack.
    pub generate_ms: u64,
    /// The memory of the gameplay instance of a pack, in bytes.
    pub gameplay_bytes: usize,
    /// The memory of each worldgen instance of a pack, in bytes.
    pub worldgen_bytes: usize,
    /// The largest state a pack may keep, in bytes.
    pub state_bytes: usize,
}

impl Default for ModLimits {
    fn default() -> Self {
        Self {
            tick_ms: 20,
            average_ms: 2.0,
            // the Abyss's worldgen load takes 680 to 800 ms on a quiet machine, past 1000 on a
            // busy one
            load_ms: 2000,
            generate_ms: 100,
            gameplay_bytes: 64 << 20,
            // an instance of the Abyss's worldgen takes about 35 MiB: 24 after its `init`, then
            // the columns it keeps
            worldgen_bytes: 64 << 20,
            state_bytes: 1 << 20,
        }
    }
}

/// The ticks the average of `ModLimits::average_ms` is taken over.
pub const AVERAGE_TICKS: usize = 200;

/// How long the operators are not warned again of a slow pack, of one over the budget of a
/// tick, or of one past a quota.
const SLOW_WARNING_EVERY: Duration = Duration::from_secs(60);

/// What a mod asks of the network, sent once the system that called it is done
/// (`super::flush_system`).
pub(crate) enum Outgoing {
    /// A line in the chat of a player.
    Tell {
        player: PlayerId,
        text: String,
    },
    /// A message of the bot `bot` in the chat, as a player's (`bots.say`).
    Say {
        bot: PlayerId,
        text: String,
    },
    /// A sound of the assets, for the players within `SOUND_RADIUS` blocks of `at`.
    Sound {
        name: String,
        at: bevy::math::Vec3,
        volume: f32,
    },
    /// A title on the screen of a player, and a line under it.
    Title {
        player: PlayerId,
        title: String,
        subtitle: String,
    },
    /// The side panel of a player, sent only when it changed (`super::Mods::sidebars`).
    Sidebar {
        player: PlayerId,
        title: String,
        lines: Vec<String>,
    },
    /// A line over the hotbar of a player; empty, none.
    ActionBar {
        player: PlayerId,
        text: String,
    },
    /// The waiting room of a player, sent only when it changed (`super::Mods::waiting_rooms`);
    /// none takes it away.
    WaitingRoom {
        player: PlayerId,
        room: Option<shared::messages::WaitingRoomView>,
    },
    /// A sound of the assets for one player alone, at no place.
    SoundHere {
        player: PlayerId,
        name: String,
        volume: f32,
        pitch: f32,
    },
    /// The look a teleport turned a player to, in radians (`ServerToClientMessage::ModLook`).
    Look {
        player: PlayerId,
        yaw: f32,
        pitch: f32,
    },
    /// The hotbar slot a mod selected for a player.
    SelectSlot {
        player: PlayerId,
        slot: u8,
    },
    /// The build zones of a player; none lifts them.
    BuildZones {
        player: PlayerId,
        zones: Option<Vec<(IVec3, IVec3)>>,
    },
    /// The recharge of an item of a player, in ticks.
    Cooldown {
        player: PlayerId,
        item: Item,
        ticks: u32,
    },
    /// A title, a line over the hotbar and a line of the chat of a player, of the language files.
    LangTitle {
        player: PlayerId,
        title: LangText,
        subtitle: LangText,
    },
    LangActionBar {
        player: PlayerId,
        text: LangText,
    },
    LangChat {
        player: PlayerId,
        text: LangText,
    },
    /// The intro card, the bar at the top and the results of a round of a player, likewise
    /// (`super::Mods::ceremonies`).
    RoundIntro {
        player: PlayerId,
        view: Option<shared::messages::RoundIntroView>,
    },
    RoundHud {
        player: PlayerId,
        view: Option<shared::messages::RoundHudView>,
    },
    RoundResults {
        player: PlayerId,
        view: Option<shared::messages::RoundResultsView>,
    },
    /// The series of rounds of a player, likewise.
    RoundSeries {
        player: PlayerId,
        view: Option<shared::messages::RoundSeriesView>,
    },
    /// A Game Night for the group of a player, as its `/night` (`super::Mods::night_asks`).
    StartNight {
        player: PlayerId,
    },
    /// The bar of a boss of a player, likewise.
    BossBar {
        player: PlayerId,
        view: Option<shared::messages::ModBossBarView>,
    },
    /// A screen of the official network for a player, as its command
    /// (`super::Mods::screen_asks`).
    OpenScreen {
        player: PlayerId,
        screen: String,
    },
    /// The plinths of the Hall of Records of the lobby (`super::Mods::hall`).
    SetHall(Vec<super::HallPlinth>),
    /// The players a player who watches may follow, likewise.
    Spectating {
        player: PlayerId,
        view: Option<Vec<shared::messages::WatchedPlayerView>>,
    },
    /// The shot of the camera of a player, likewise.
    CameraShot {
        player: PlayerId,
        view: Option<shared::messages::CameraShotView>,
    },
    /// The replay of a player, likewise, its window in ticks of the world.
    Replay {
        player: PlayerId,
        view: Option<shared::messages::ReplayView>,
    },
    /// A change of the scenery of the pack `pack`, its id the mod's (`super::Mods::scenery`).
    Scenery {
        pack: String,
        change: shared::messages::SceneryChange,
    },
    /// The shop of a mod shown to a player, likewise; one that opens is sent even unchanged.
    Shop {
        player: PlayerId,
        view: Option<shared::messages::ShopView>,
    },
}

/// What `init` registered, as it asked, before it is checked against the content.
#[derive(Default)]
pub(super) struct Registrations {
    /// The commands, with their usage.
    pub(super) commands: Vec<(String, String)>,
    /// Those of them for every player (`command-for-all`).
    pub(super) open_commands: Vec<String>,
    /// Whether it asked for the events of the players (`on-players`), and of the blocks
    /// (`on-blocks`).
    pub(super) players: bool,
    pub(super) blocks: bool,
    /// Whether it asked for the messages of the chat (`on-chat`).
    pub(super) chat: bool,
    /// Whether it asked for the answers of the official network (`on-network`).
    pub(super) network: bool,
    /// The blocks of `on-use`, and of `on-random-tick`.
    pub(super) uses: Vec<u16>,
    pub(super) random_ticks: Vec<u16>,
    /// The places of `/locate`.
    pub(super) places: Vec<String>,
    /// The ticks between two calls of `tick`, the last `every` asked.
    pub(super) every: Option<u32>,
    /// The kinds of mobs of `think`.
    pub(super) thinks: Vec<u16>,
    /// The items of `on-use-item`.
    pub(super) used_items: Vec<u16>,
    /// The kinds of mobs of `on-use-mob`.
    pub(super) used_mobs: Vec<u16>,
}

/// The ground of the world the mods read (`terrain`): the generator's noises and reserved boxes,
/// or those of the seed and the settings of the world until the server made its generator.
pub(super) struct Terrain {
    pub(super) seed: u32,
    /// The settings of the world, whose noises and lair are made from them on first use; none
    /// once the generator gave them.
    settings: Option<WorldGenSettings>,
    noises: Option<Arc<TerrainNoises>>,
    bottom: i32,
    /// The boxes of what the engine builds once in the world, `min` and `max` included.
    reserved: Option<Vec<(IVec3, IVec3)>>,
}

impl Terrain {
    /// The ground of the generator whose noises are `noises`, whose lowest height is `bottom`
    /// and whose unique structures fill `reserved`, for the world of `seed`.
    pub(super) fn new(
        seed: u32,
        noises: Arc<TerrainNoises>,
        bottom: i32,
        reserved: Vec<(IVec3, IVec3)>,
    ) -> Self {
        Self {
            seed,
            settings: None,
            noises: Some(noises),
            bottom,
            reserved: Some(reserved),
        }
    }

    /// The ground of the world of `seed` and `settings`, before its generator exists: its
    /// noises are the settings', and its reserved boxes the lair's when the settings have
    /// dungeons, both made on first use.
    pub(super) fn of_seed(seed: u32, settings: &WorldGenSettings) -> Self {
        Self {
            seed,
            settings: Some(settings.clone()),
            noises: None,
            bottom: settings.underground().bottom(),
            reserved: None,
        }
    }

    /// The noises of the ground.
    pub(super) fn noises(&mut self) -> &TerrainNoises {
        let (seed, settings) = (self.seed, &self.settings);
        self.noises.get_or_insert_with(|| {
            let settings = settings.clone().unwrap_or_default();
            Arc::new(TerrainNoises::with(
                seed,
                &settings,
                Biomes::of(settings.biomes),
            ))
        })
    }

    /// The lowest height of the world.
    pub(super) fn bottom(&self) -> i32 {
        self.bottom
    }

    /// The boxes of what the engine builds once in the world: the lair of the Ember Mother.
    pub(super) fn reserved(&mut self) -> &[(IVec3, IVec3)] {
        if self.reserved.is_none() {
            let settings = self.settings.clone().unwrap_or_default();
            let seed = self.seed;
            let boxes = settings
                .dungeons
                .then(|| lair_box(lair::centre(seed, self.noises(), settings.underground())))
                .into_iter()
                .collect();
            self.reserved = Some(boxes);
        }
        self.reserved.as_deref().expect("made above")
    }
}

/// The box the lair of the Ember Mother around `centre`, the centre of its ground, fills: `REACH`
/// across from its centre, from `REACH` under its ground up to its roof.
pub(super) fn lair_box(centre: IVec3) -> (IVec3, IVec3) {
    let reach = IVec3::new(lair::REACH, 0, lair::REACH);
    (
        centre - reach - IVec3::Y * lair::REACH,
        centre + reach + IVec3::Y * lair::ROOF,
    )
}

/// The reserved boxes of the world `generator` makes: those its `terrain` imports give the
/// mods (`Terrain::reserved`).
pub fn reserved_of(generator: &WorldGenerator) -> Vec<(IVec3, IVec3)> {
    generator
        .lair()
        .map(|lair| lair_box(lair.centre))
        .into_iter()
        .collect()
}

/// The data of a store that the imports both worlds have, `log`, `content` and `terrain`,
/// reach (`host`).
pub(super) trait SharedImports {
    /// The name of the pack, which its lines of the log carry.
    fn pack(&self) -> &str;
    /// The ground of the world.
    fn terrain(&mut self) -> &mut Terrain;
    /// Keeps the line `message` the mod logged at `level`, which the call that failed tells.
    fn keep_line(&mut self, level: rustcraft::modapi::log::Level, message: String);
    /// What the mod pushed out of its sandbox, against its quotas.
    fn spent(&mut self) -> &mut Spent;
}

/// The data of the store of a pack: what its imports reach.
pub(crate) struct HostState {
    /// The world, swapped in for the time of a call (`Pack::call`), empty otherwise.
    pub(crate) world: ServerWorldMap,
    pub(crate) outbox: Vec<Outgoing>,
    /// What the mod pushed out of its sandbox in the tick, against its quotas.
    pub(crate) spent: Spent,
    /// The name of the pack, which its lines of the log carry.
    pub(super) pack: String,
    /// The server's tick.
    pub(super) now: u64,
    /// The movers the mod spawned (`movers`).
    pub(super) movers: std::collections::BTreeSet<shared::world::MoverId>,
    /// Whether `init` runs, the only time the registry is open.
    pub(super) registering: bool,
    /// What `init` registered.
    pub(super) registered: Registrations,
    /// The ground of the world.
    pub(super) terrain: Terrain,
    /// The last error the mod logged during the call: the message of its panic, when it traps.
    pub(super) last_error: Option<String>,
    /// The last warning the mod logged during the call: why its `load-state` dropped a state.
    pub(super) last_warning: Option<String>,
    /// The rules of the world as the mod reads them: the server's of the end of the last tick,
    /// with the mod's own changes since.
    pub(super) rules: WorldRules,
    /// The changes of the rules the mod asked for since the end of the last tick, in order
    /// (`Mods::sync_rules`).
    pub(super) rule_sets: Vec<(&'static str, bool)>,
    /// The changes of the rules that hold a number, likewise (`rules.set-number`).
    pub(super) number_sets: Vec<(&'static str, u32)>,
    /// The changes of the rules that hold one of a few words, likewise (`rules.set-choice`).
    pub(super) choice_sets: Vec<(&'static str, &'static str)>,
    /// The link to the hub of a server of the official network (`network`); none elsewhere.
    pub(super) network: Option<NetworkHandle>,
    /// The folder of the pack, whose `maps/` holds its saved maps (`maps`); none in the tests of
    /// the host.
    pub(super) dir: Option<PathBuf>,
    /// The saved maps the mod read, by name, read again by the next instance.
    pub(super) maps: HashMap<String, Arc<SavedMap>>,
    /// What its `pack.toml` lets the mod ask of the server (`capabilities`): every capability
    /// unless the manifest restricts it.
    pub(super) capabilities: PackCapabilities,
    /// The capabilities the mod was refused, each warned of once (`HostState::granted`).
    pub(super) denied: std::collections::BTreeSet<&'static str>,
    limits: StoreLimits,
    wasi: WasiCtx,
    table: ResourceTable,
}

impl HostState {
    /// The data of a new store of the pack `pack`, whose memory `limits` bound, reading the
    /// ground of `terrain`.
    pub(super) fn new(pack: &str, limits: &ModLimits, terrain: Terrain) -> Self {
        Self {
            world: ServerWorldMap::default(),
            outbox: Vec::new(),
            spent: Spent::default(),
            pack: pack.to_string(),
            now: 0,
            movers: Default::default(),
            registering: false,
            registered: Registrations::default(),
            terrain,
            last_error: None,
            last_warning: None,
            rules: WorldRules::default(),
            rule_sets: Vec::new(),
            number_sets: Vec::new(),
            choice_sets: Vec::new(),
            network: None,
            dir: None,
            maps: HashMap::new(),
            capabilities: PackCapabilities::unrestricted(),
            denied: std::collections::BTreeSet::new(),
            limits: StoreLimitsBuilder::new()
                .memory_size(limits.gameplay_bytes)
                .trap_on_grow_failure(true)
                .build(),
            wasi: WasiCtxBuilder::new().build(),
            table: ResourceTable::new(),
        }
    }
}

impl SharedImports for HostState {
    fn pack(&self) -> &str {
        &self.pack
    }

    fn terrain(&mut self) -> &mut Terrain {
        &mut self.terrain
    }

    fn keep_line(&mut self, level: rustcraft::modapi::log::Level, message: String) {
        use rustcraft::modapi::log::Level;
        match level {
            Level::Info => {}
            Level::Warn => self.last_warning = Some(message),
            Level::Error => self.last_error = Some(message),
        }
    }

    fn spent(&mut self) -> &mut Spent {
        &mut self.spent
    }
}

impl WasiView for HostState {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

/// The engine of the mods, the linker of the gameplay mods, and the thread that ticks the
/// epoch of the engine while they live, or while the worldgen mods made with it do.
pub struct Runtime {
    pub(super) engine: Engine,
    linker: Linker<HostState>,
    pub(super) ticker: Arc<Ticker>,
}

impl Runtime {
    pub fn new() -> Result<Self, String> {
        let engine = Engine::new(&engine_config()).map_err(|err| err.to_string())?;
        let mut linker = Linker::new(&engine);
        wasmtime_wasi::p2::add_to_linker_sync(&mut linker).map_err(|err| err.to_string())?;
        Gameplay::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state)
            .map_err(|err| err.to_string())?;
        let ticker = Arc::new(Ticker::start(engine.clone()));
        Ok(Self {
            engine,
            linker,
            ticker,
        })
    }
}

/// Whether the gameplay component `component`, compiled for `engine`, links with the imports of
/// the server and has the exports it calls (`built::check_built`).
pub(super) fn links(engine: &Engine, component: &Component) -> wasmtime::Result<()> {
    let mut linker = Linker::<HostState>::new(engine);
    wasmtime_wasi::p2::add_to_linker_sync(&mut linker)?;
    Gameplay::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state)?;
    GameplayPre::new(linker.instantiate_pre(component)?)?;
    Ok(())
}

/// The configuration of the engine of the mods, which their compiled code is made for.
pub(super) fn engine_config() -> Config {
    let mut config = Config::new();
    config
        .concurrency_support(false)
        .epoch_interruption(true)
        .cranelift_nan_canonicalization(true);
    config
}

/// Moves the epoch of an engine on every `EPOCH_TICK`, until dropped.
pub(super) struct Ticker {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Ticker {
    fn start(engine: Engine) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = thread::Builder::new()
            .name("mods epoch".to_string())
            .spawn(move || {
                while !stopped.load(Ordering::Relaxed) {
                    engine.increment_epoch();
                    thread::sleep(EPOCH_TICK);
                }
            })
            .expect("a thread for the epoch of the mods");
        Self {
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for Ticker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The gameplay mod of a pack: its instance, the commands it registered, and what it spent of
/// the budget.
pub(crate) struct Pack {
    pub(crate) name: String,
    /// A store is not `Sync`: the cell lends it to `&mut self` alone.
    store: SyncCell<Store<HostState>>,
    gameplay: Gameplay,
    /// The names of its commands.
    pub(super) commands: Vec<String>,
    /// The usage of each of them, by name, as it registered it.
    pub(super) usages: std::collections::BTreeMap<String, String>,
    /// Those of them that every player may run, operators or not.
    pub(super) open_commands: Vec<String>,
    /// Whether it gets the events of the players (`on-players`) and of the blocks
    /// (`on-blocks`).
    pub(super) players: bool,
    pub(super) blocks: bool,
    /// Whether it gets the messages of the chat (`on-chat`).
    pub(super) chat: bool,
    /// Whether it gets the answers of the official network (`on-network`).
    pub(super) network: bool,
    /// The `Scripted` blocks whose uses it gets, and the blocks whose random ticks it gets.
    pub(super) uses: HashSet<Block>,
    pub(super) random_ticks: HashSet<Block>,
    /// The places of `/locate` it finds.
    pub(super) places: Vec<String>,
    /// The ticks between two calls of its `tick`, if it asked for them.
    pub(super) every: Option<u32>,
    /// The kinds of mobs whose mobs its `think` is given, kinds of packs, in the order it
    /// registered them.
    pub(super) thinks: Vec<Kind>,
    /// The items whose right clicks it gets (`on-use-item`).
    pub(super) used_items: Vec<Item>,
    /// The kinds of mobs whose right clicks it gets (`on-use-mob`).
    pub(super) used_mobs: Vec<Kind>,
    /// Set by a trap: its hooks are skipped.
    pub(super) disabled: bool,
    /// A hash of the `gameplay.wasm` it was made from, which a reload compares.
    pub(super) source: u64,
    tick_ms: u64,
    average_ms: f64,
    load_ms: u64,
    state_bytes: usize,
    /// The time its calls took in this tick.
    used: Duration,
    /// The time its calls took in each of the last ticks, up to `AVERAGE_TICKS`.
    recent: std::collections::VecDeque<Duration>,
    /// When the operators were last warned it is slow.
    warned: Option<Instant>,
    /// When the operators were last warned its calls went over the budget of a tick.
    warned_over: Option<Instant>,
    /// When the operators were last warned it went past a quota (`host::Quota`).
    warned_quota: Option<Instant>,
    /// What is to be told of it.
    pub(super) notices: Vec<Notice>,
}

impl Pack {
    /// Loads the `gameplay.wasm` of the pack `name` in `dir` and runs its `init`, whose commands
    /// must be neither the game's nor one of `taken`, those of the other packs. Its imports read
    /// the ground of `terrain`, `init` included, and reach the hub through `network` on a server
    /// of the official network.
    pub(super) fn load(
        runtime: &Runtime,
        name: &str,
        dir: &Path,
        limits: &ModLimits,
        taken: &[String],
        terrain: Terrain,
        network: Option<NetworkHandle>,
    ) -> Result<Self, String> {
        let file = dir.join("gameplay.wasm");
        let bytes =
            std::fs::read(&file).map_err(|err| format!("cannot read {}: {err}", file.display()))?;
        let source = source_hash(&bytes);
        let component = compile(&runtime.engine, &bytes)
            .map_err(|err| format!("{} is not a component: {err}", file.display()))?;
        let mut state = HostState::new(name, limits, terrain);
        state.network = network;
        state.dir = Some(dir.to_path_buf());
        state.capabilities = PackCapabilities::of_pack_dir(name, dir);
        let mut store = Store::new(&runtime.engine, state);
        store.limiter(|state| &mut state.limits);
        watch(&mut store, name);
        let start = Instant::now();
        let gameplay = Gameplay::instantiate(&mut store, &component, &runtime.linker)
            .map_err(|err| super::built::link_error(name, &format!("{err:#}")))?;

        store.data_mut().registering = true;
        let init = gameplay.call_init(&mut store);
        store.data_mut().registering = false;
        if let Err(err) = init {
            return Err(trap_reason(&err, store.data_mut()));
        }
        let over = over_budget(name, "init", start.elapsed(), limits.load_ms);

        let registered = std::mem::take(&mut store.data_mut().registered);
        let mut commands = Vec::new();
        let mut usages = std::collections::BTreeMap::new();
        for (command, usage) in registered.commands {
            if COMMANDS.iter().any(|known| known.name == command)
                || OPEN_COMMANDS.contains(&command.as_str())
            {
                return Err(format!("/{command} is a command of the game"));
            }
            if taken.contains(&command) {
                return Err(format!("/{command} is a command of another mod"));
            }
            if !commands.contains(&command) {
                usages.insert(command.clone(), usage);
                commands.push(command);
            }
        }
        let uses = registered
            .uses
            .into_iter()
            .map(|number| {
                let (id, name) = block_named_by("on-use", number)?;
                if id.behaviour() != Behaviour::Scripted {
                    return Err(format!(
                        "on-use names {name}, which is not behaviour: Scripted"
                    ));
                }
                Ok(id)
            })
            .collect::<Result<_, String>>()?;
        let random_ticks = registered
            .random_ticks
            .into_iter()
            .map(|number| Ok(block_named_by("on-random-tick", number)?.0))
            .collect::<Result<_, String>>()?;
        let mut places = Vec::new();
        for place in registered.places {
            if parse_command(&format!("locate {place}")).is_ok() {
                return Err(format!("/locate {place} is a place of the game"));
            }
            if !places.contains(&place) {
                places.push(place);
            }
        }
        let mut thinks = Vec::new();
        for number in registered.thinks {
            let kind = mob_named_by_think(number)?;
            if !thinks.contains(&kind) {
                thinks.push(kind);
            }
        }
        let mut used_items = Vec::new();
        for number in registered.used_items {
            if usize::from(number) >= content().items.len() {
                return Err(format!(
                    "on-use-item names item {number}, which the content does not have"
                ));
            }
            let item = Item::from_index(number);
            if !used_items.contains(&item) {
                used_items.push(item);
            }
        }
        let mut used_mobs = Vec::new();
        for number in registered.used_mobs {
            let Some(kind) = content().mob_kind(usize::from(number)) else {
                return Err(format!(
                    "on-use-mob names mob {number}, which the content does not have"
                ));
            };
            if !used_mobs.contains(&kind) {
                used_mobs.push(kind);
            }
        }
        if registered.every == Some(0) {
            return Err("every 0 ticks: it must be at least 1".to_string());
        }
        let open_commands = registered
            .open_commands
            .into_iter()
            .filter(|command| commands.contains(command))
            .collect();
        Ok(Self {
            name: name.to_string(),
            store: SyncCell::new(store),
            gameplay,
            commands,
            usages,
            open_commands,
            players: registered.players,
            blocks: registered.blocks,
            chat: registered.chat,
            network: registered.network,
            uses,
            random_ticks,
            places,
            every: registered.every,
            thinks,
            used_items,
            used_mobs,
            disabled: false,
            source,
            tick_ms: limits.tick_ms,
            average_ms: limits.average_ms,
            load_ms: limits.load_ms,
            state_bytes: limits.state_bytes,
            used: Duration::ZERO,
            recent: Default::default(),
            warned: None,
            warned_over: None,
            warned_quota: None,
            notices: over.into_iter().map(Notice::operators).collect(),
        })
    }

    /// Calls the mod through `f` on `world_map`, which the store holds for the time of the call,
    /// and adds its time to the tick's (`end_tick`). Returns what `f` returned, or `None` when
    /// the pack is disabled, or when the call trapped, which disables it. What the call had
    /// changed of the world stays.
    pub(crate) fn call<R>(
        &mut self,
        world_map: &mut ServerWorldMap,
        hook: &'static str,
        f: impl FnOnce(&Gameplay, &mut Store<HostState>) -> wasmtime::Result<R>,
    ) -> Option<R> {
        if self.disabled {
            return None;
        }
        self.store.get().set_epoch_deadline(STILL_RUNNING_EPOCHS);
        self.store.get().data_mut().last_error = None;
        std::mem::swap(world_map, &mut self.store.get().data_mut().world);
        // the saved maps the mod placed in its `init`, on the empty world the store held then
        if !world_map.placed_maps.is_empty() {
            let early = std::mem::take(&mut world_map.placed_maps);
            let world = &mut self.store.get().data_mut().world;
            world.placed_maps.absorb(early, &mut world.chunks);
        }
        let start = Instant::now();
        let result = f(&self.gameplay, self.store.get());
        let elapsed = start.elapsed();
        self.used += elapsed;
        crate::perf::note_mod_call(&self.name, hook, elapsed);
        std::mem::swap(world_map, &mut self.store.get().data_mut().world);
        match result {
            Ok(value) => Some(value),
            Err(err) => {
                let reason = trap_reason(&err, self.store.get().data_mut());
                self.disable(&reason);
                None
            }
        }
    }

    /// The state of the mod (`save-state`), timed against `ModLimits::load_ms`. Why it could
    /// not be had: the call failed, which disables the pack (an instance that trapped cannot be
    /// entered again), or the state is over `ModLimits::state_bytes`.
    pub(super) fn save_state(&mut self, world_map: &mut ServerWorldMap) -> Result<Vec<u8>, String> {
        let state = self
            .call_unbudgeted(world_map, "save-state", |gameplay, store| {
                gameplay.call_save_state(store)
            })
            .inspect_err(|reason| self.disable(reason))?;
        self.check_state_size(state.len())?;
        Ok(state)
    }

    /// Hands `state` to the mod (`load-state`), timed against `ModLimits::load_ms`. Returns the
    /// warning the mod logged meanwhile, such as why it dropped a state it could not read. Why
    /// it could not be handed: the call failed, or `state` is over `ModLimits::state_bytes`.
    pub(super) fn load_state(
        &mut self,
        world_map: &mut ServerWorldMap,
        state: &[u8],
    ) -> Result<Option<String>, String> {
        self.check_state_size(state.len())?;
        self.store.get().data_mut().last_warning = None;
        self.call_unbudgeted(world_map, "load-state", |gameplay, store| {
            gameplay.call_load_state(store, state)
        })?;
        Ok(self.store.get().data_mut().last_warning.take())
    }

    fn check_state_size(&self, bytes: usize) -> Result<(), String> {
        if bytes > self.state_bytes {
            return Err(format!(
                "its state is {bytes} bytes, over the {} allowed",
                self.state_bytes
            ));
        }
        Ok(())
    }

    /// Calls the mod through `f` on `world_map`, as `call` does but outside the budget of the
    /// tick: past `ModLimits::load_ms`, the operators are warned. A failure, named after the
    /// `export` called, does not disable the pack: the caller decides.
    fn call_unbudgeted<R>(
        &mut self,
        world_map: &mut ServerWorldMap,
        export: &str,
        f: impl FnOnce(&Gameplay, &mut Store<HostState>) -> wasmtime::Result<R>,
    ) -> Result<R, String> {
        self.store.get().set_epoch_deadline(STILL_RUNNING_EPOCHS);
        self.store.get().data_mut().last_error = None;
        std::mem::swap(world_map, &mut self.store.get().data_mut().world);
        let start = Instant::now();
        let result = f(&self.gameplay, self.store.get());
        let took = start.elapsed();
        std::mem::swap(world_map, &mut self.store.get().data_mut().world);
        if let Some(over) = over_budget(&self.name, export, took, self.load_ms) {
            self.notices.push(Notice::operators(over));
        }
        result.map_err(|err| {
            let reason = trap_reason(&err, self.store.get().data_mut());
            format!("its {export} failed: {reason}")
        })
    }

    /// Disables the pack, and tells the operators why.
    pub(super) fn disable(&mut self, reason: &str) {
        self.disabled = true;
        self.notices.push(Notice::operators(format!(
            "Mod {} disabled: {reason}",
            self.name
        )));
    }

    /// Closes the tick of `now`: what the calls took is added to the average, and the
    /// operators are warned when it is over the budget of a tick, when the average is over its
    /// own, or when the tick went past a quota of what the mod may push out of its sandbox, at
    /// most once a minute each.
    pub(super) fn end_tick(&mut self, now: Instant) {
        let spent = std::mem::take(&mut self.store.get().data_mut().spent);
        let warned_lately = |warned: Option<Instant>| {
            warned.is_some_and(|warned| now.duration_since(warned) < SLOW_WARNING_EVERY)
        };
        if let Some(over) = spent.over() {
            if !warned_lately(self.warned_quota) {
                self.warned_quota = Some(now);
                self.notices.push(Notice::operators(format!(
                    "Mod {} went past its quota in a tick: {over}; the rest was dropped",
                    self.name
                )));
            }
        }
        if self.used > Duration::from_millis(self.tick_ms) && !warned_lately(self.warned_over) {
            self.warned_over = Some(now);
            self.notices.push(Notice::operators(format!(
                "Mod {} took {} ms in a tick, over its {} ms",
                self.name,
                self.used.as_millis(),
                self.tick_ms
            )));
        }
        if self.recent.len() == AVERAGE_TICKS {
            self.recent.pop_front();
        }
        self.recent.push_back(std::mem::take(&mut self.used));
        if self.disabled || self.recent.len() < AVERAGE_TICKS {
            return;
        }
        let average =
            self.recent.iter().sum::<Duration>().as_secs_f64() * 1e3 / AVERAGE_TICKS as f64;
        if average > self.average_ms && !warned_lately(self.warned) {
            self.warned = Some(now);
            self.notices.push(Notice::operators(format!(
                "Mod {} is slow: {average:.1} ms per tick over the last {AVERAGE_TICKS} ticks",
                self.name
            )));
        }
    }

    pub(super) fn set_now(&mut self, now: u64) {
        self.store.get().data_mut().now = now;
    }

    /// Sets the ground the mod reads.
    pub(super) fn set_terrain(&mut self, terrain: Terrain) {
        self.store.get().data_mut().terrain = terrain;
    }

    pub(super) fn take_outbox(&mut self) -> Vec<Outgoing> {
        std::mem::take(&mut self.store.get().data_mut().outbox)
    }

    /// The lines told, the titles shown and the lines over the hotbar waiting in the outbox,
    /// taken out of it (`Mods::take_told`).
    pub(super) fn take_told(&mut self) -> Vec<(PlayerId, LangText)> {
        let plain = |text: &str| LangText {
            key: text.to_string(),
            args: Vec::new(),
        };
        let outbox = &mut self.store.get().data_mut().outbox;
        let mut told = Vec::new();
        outbox.retain(|outgoing| {
            match outgoing {
                Outgoing::Tell { player, text } => told.push((*player, plain(text))),
                Outgoing::LangChat { player, text } => told.push((*player, text.clone())),
                Outgoing::Title {
                    player,
                    title,
                    subtitle,
                } => {
                    told.push((*player, plain(title)));
                    told.push((*player, plain(subtitle)));
                }
                Outgoing::LangTitle {
                    player,
                    title,
                    subtitle,
                } => {
                    told.push((*player, title.clone()));
                    told.push((*player, subtitle.clone()));
                }
                Outgoing::ActionBar { player, text } => told.push((*player, plain(text))),
                Outgoing::LangActionBar { player, text } => told.push((*player, text.clone())),
                _ => return true,
            }
            false
        });
        told
    }

    /// The verdicts of the results waiting in the outbox, taken out of it
    /// (`Mods::take_verdicts`).
    pub(super) fn take_replays(&mut self) -> Vec<(PlayerId, Option<shared::messages::ReplayView>)> {
        let outbox = &mut self.store.get().data_mut().outbox;
        let mut replays = Vec::new();
        outbox.retain(|outgoing| match outgoing {
            Outgoing::Replay { player, view } => {
                replays.push((*player, view.clone()));
                false
            }
            _ => true,
        });
        replays
    }

    pub(super) fn take_verdicts(&mut self) -> Vec<(PlayerId, shared::messages::RoundVerdict)> {
        let outbox = &mut self.store.get().data_mut().outbox;
        let mut verdicts = Vec::new();
        outbox.retain(|outgoing| match outgoing {
            Outgoing::RoundResults {
                player,
                view: Some(view),
            } => {
                verdicts.push((*player, view.verdict));
                false
            }
            _ => true,
        });
        verdicts
    }

    /// The changes of the rules the mod asked for since the last call, in order.
    pub(super) fn take_rule_sets(&mut self) -> Vec<(&'static str, bool)> {
        std::mem::take(&mut self.store.get().data_mut().rule_sets)
    }

    /// The changes of the rules that hold a number the mod asked for since the last call, in
    /// order.
    pub(super) fn take_number_sets(&mut self) -> Vec<(&'static str, u32)> {
        std::mem::take(&mut self.store.get().data_mut().number_sets)
    }

    /// The changes of the rules that hold one of a few words the mod asked for since the last
    /// call, in order.
    pub(super) fn take_choice_sets(&mut self) -> Vec<(&'static str, &'static str)> {
        std::mem::take(&mut self.store.get().data_mut().choice_sets)
    }

    /// Sets the rules the mod reads.
    pub(super) fn set_rules(&mut self, rules: WorldRules) {
        self.store.get().data_mut().rules = rules;
    }
}

/// The block of the number `number`, which the registration `what` gave, and its name; why
/// not, when the content has no such block.
fn block_named_by(what: &str, number: u16) -> Result<(Block, String), String> {
    let content = content();
    match content.block_names.get(usize::from(number)) {
        Some(name) => Ok((Block::from_index(number), name.clone())),
        None => Err(format!(
            "{what} names block {number}, which the content does not have"
        )),
    }
}

/// The kind of mobs of the number `number`, which `think` gave: why not, when the content has
/// no such kind or when it is not a kind of a pack.
fn mob_named_by_think(number: u16) -> Result<Kind, String> {
    let content = content();
    let Some(kind) = content.mob_kind(usize::from(number)) else {
        return Err(format!(
            "think names mob {number}, which the content does not have"
        ));
    };
    if !kind.is_scripted() {
        let name = &content.mob_names[kind.index()];
        return Err(format!("think names {name}, which is not a kind of a pack"));
    }
    Ok(kind)
}

/// A hash of the bytes of a `gameplay.wasm` or a `worldgen.wasm`, to tell whether it changed.
/// The compiled code of the components compiled in this process, by [`compiled_key`]: a server
/// started again (a world opened again, a game of the bench) does not compile its mods again.
/// The oldest first, at most [`CACHED_IN_MEMORY`].
static COMPILED: std::sync::Mutex<Vec<(u64, Arc<[u8]>)>> = std::sync::Mutex::new(Vec::new());
/// The most compiled components the folder of the cache keeps, the oldest removed past it: each
/// save of a mod while it is worked on is a new one. The folder is shared by the checkouts of
/// this computer, each with its own build of every mod (a checkout has dozens of them).
const CACHED_FILES: usize = 256;
/// The most compiled components a process keeps in memory, the oldest dropped past it.
const CACHED_IN_MEMORY: usize = 48;

/// Compiles the component `bytes` for `engine`, or takes its code compiled earlier, by this
/// process or by another on this computer (`~/.cache/rustcraft/wasm`): compiling the Abyss's
/// worldgen takes a second and a half, loading its code a few milliseconds.
pub(super) fn compile(engine: &Engine, bytes: &[u8]) -> wasmtime::Result<Component> {
    let key = compiled_key(engine, bytes);
    let in_memory = COMPILED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .find(|(known, _)| *known == key)
        .map(|(_, code)| code.clone());
    let file = cache_folder().map(|folder| folder.join(format!("{key:016x}.cwasm")));
    let cached = in_memory.or_else(|| {
        let file = file.as_ref()?;
        let code = std::fs::read(file).ok()?;
        // used now: the last the folder's pruning removes
        let _ = std::fs::File::options()
            .write(true)
            .open(file)
            .and_then(|opened| opened.set_modified(std::time::SystemTime::now()));
        Some(Arc::from(code))
    });
    if let Some(code) = cached {
        // SAFETY: the code is what `Component::serialize` wrote for an engine of the same
        // configuration (the key holds its compatibility hash), which wasmtime checks again
        match unsafe { Component::deserialize(engine, &code) } {
            Ok(component) => {
                remember(key, code);
                return Ok(component);
            }
            Err(err) => warn!("A compiled mod of the cache is refused, compiled again: {err}"),
        }
    }
    let component = Component::from_binary(engine, bytes)?;
    if let Ok(code) = component.serialize() {
        let code: Arc<[u8]> = Arc::from(code);
        if let Some(file) = file {
            store_compiled(&file, &code);
        }
        remember(key, code);
    }
    Ok(component)
}

/// The key of the code of the component `bytes` compiled for `engine`.
fn compiled_key(engine: &Engine, bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    engine.precompile_compatibility_hash().hash(&mut hasher);
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// Keeps `code` in memory as the last used, past the oldest beyond [`CACHED_IN_MEMORY`].
fn remember(key: u64, code: Arc<[u8]>) {
    let mut compiled = COMPILED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    compiled.retain(|(known, _)| *known != key);
    compiled.push((key, code));
    let over = compiled.len().saturating_sub(CACHED_IN_MEMORY);
    compiled.drain(..over);
}

/// Compiles the components of `files` that are not in the cache yet ([`compile`]), one after
/// the other on this thread: the bench (`crate::bench`) has the mods of every game compiled
/// while one is played, so that the next opens at once. A file that cannot be read or compiled
/// is left for when it is loaded, which tells why.
pub fn warm_compiled(files: &[PathBuf]) {
    let Ok(engine) = Engine::new(&engine_config()) else {
        return;
    };
    for file in files {
        if let Ok(bytes) = std::fs::read(file) {
            let _ = compile(&engine, &bytes);
        }
    }
}

/// The folder of the compiled mods of this computer: `$XDG_CACHE_HOME/rustcraft/wasm`, else
/// `~/.cache/rustcraft/wasm`; none without either.
fn cache_folder() -> Option<PathBuf> {
    // the unit tests keep to the memory of their process
    if cfg!(test) {
        return None;
    }
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".cache")))?;
    Some(base.join("rustcraft").join("wasm"))
}

/// Writes `code` to `file` through a temporary name, then removes the oldest files of its folder
/// past [`CACHED_FILES`]. A cache that cannot be written is only slower.
fn store_compiled(file: &Path, code: &[u8]) {
    let Some(folder) = file.parent() else {
        return;
    };
    let temporary = file.with_extension(format!("{}.tmp", std::process::id()));
    let written = std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::write(&temporary, code))
        .and_then(|()| std::fs::rename(&temporary, file));
    if let Err(err) = written {
        let _ = std::fs::remove_file(&temporary);
        debug!(
            "Could not keep a compiled mod in {}: {err}",
            folder.display()
        );
        return;
    }
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let path = entry.path();
            let modified = entry.metadata().ok()?.modified().ok()?;
            (path.extension()? == "cwasm").then_some((modified, path))
        })
        .collect();
    if files.len() > CACHED_FILES {
        files.sort();
        for (_, path) in &files[..files.len() - CACHED_FILES] {
            let _ = std::fs::remove_file(path);
        }
    }
}

pub(super) fn source_hash(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// Why a call that failed with `err` failed, from the panic the mod logged when there is one:
/// `None` when it was interrupted, having run past its deadline.
fn trap_reason(err: &wasmtime::Error, state: &mut HostState) -> String {
    reason_of(err, state.last_error.take())
}

/// Why a call that failed with `err` failed: `panic`, the panic the mod logged, when there is
/// one.
pub(super) fn reason_of(err: &wasmtime::Error, panic: Option<String>) -> String {
    // the root cause, without the backtrace of the guest the error carries
    panic.unwrap_or_else(|| err.root_cause().to_string())
}

/// The warning to the operators of a call of `what` of the mod of `pack` that took `took`, if
/// that is over its budget of `budget_ms`.
/// Whether `line` of the chat is the warning of a mod over one of its time budgets (a tick, its
/// average, a load, a chunk of its worldgen), which a server on a loaded machine sends its
/// operators at any time: tests that wait for an answer leave these aside.
pub fn is_time_warning(line: &str) -> bool {
    line.starts_with("Mod ") && (line.contains(", over its ") || line.contains(" is slow: "))
}

pub(super) fn over_budget(
    pack: &str,
    what: &str,
    took: Duration,
    budget_ms: u64,
) -> Option<String> {
    (took > Duration::from_millis(budget_ms)).then(|| {
        format!(
            "Mod {pack}: its {what} took {} ms, over its {budget_ms} ms",
            took.as_millis()
        )
    })
}

/// Makes the calls into `store`, of the mod of `pack`, log that they have not returned after
/// each `STILL_RUNNING_EVERY` (from the deadline set before each), where the epoch would
/// interrupt them.
pub(super) fn watch<T>(store: &mut Store<T>, pack: &str) {
    let pack = pack.to_string();
    store.set_epoch_deadline(STILL_RUNNING_EPOCHS);
    store.epoch_deadline_callback(move |_| {
        warn!(
            "Mod {pack}: a call has run {} s more without returning; its thread waits for it",
            STILL_RUNNING_EVERY.as_secs()
        );
        Ok(UpdateDeadline::Continue(STILL_RUNNING_EPOCHS))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::testing::fixture;
    use wasmtime::Trap;

    fn load(file: &str) -> Result<Pack, String> {
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy(fixture("probe", file), dir.path().join("gameplay.wasm")).unwrap();
        let runtime = Runtime::new().unwrap();
        Pack::load(
            &runtime,
            "probe",
            dir.path(),
            &ModLimits::default(),
            &[],
            Terrain::of_seed(0, &WorldGenSettings::default()),
            None,
        )
    }

    #[test]
    fn a_component_compiled_once_is_taken_from_the_cache_by_another_engine() {
        let bytes = std::fs::read(fixture("probe", "gameplay.wasm")).unwrap();
        let first = Engine::new(&engine_config()).unwrap();
        compile(&first, &bytes).unwrap();
        let second = Engine::new(&engine_config()).unwrap();
        let key = compiled_key(&second, &bytes);
        assert_eq!(
            key,
            compiled_key(&first, &bytes),
            "same configuration, same key"
        );
        assert!(COMPILED
            .lock()
            .unwrap()
            .iter()
            .any(|(known, _)| *known == key));
        // the code of the cache makes a component of the second engine that instantiates
        let component = compile(&second, &bytes).unwrap();
        let mut linker = Linker::<HostState>::new(&second);
        wasmtime_wasi::p2::add_to_linker_sync(&mut linker).unwrap();
        Gameplay::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state).unwrap();
        assert!(linker.instantiate_pre(&component).is_ok());
    }

    #[test]
    fn the_folder_of_the_cache_keeps_the_last_files_used() {
        let folder = tempfile::tempdir().unwrap();
        for n in 0..CACHED_FILES + 3 {
            let file = folder.path().join(format!("{n:016x}.cwasm"));
            store_compiled(&file, b"code");
            let at = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(n as u64 + 1);
            std::fs::File::options()
                .write(true)
                .open(&file)
                .unwrap()
                .set_modified(at)
                .unwrap();
        }
        store_compiled(&folder.path().join("ffffffffffffffff.cwasm"), b"code");
        let mut names: Vec<String> = std::fs::read_dir(folder.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names.len(), CACHED_FILES);
        assert!(
            !names.contains(&format!("{:016x}.cwasm", 3)),
            "the oldest are gone"
        );
        assert!(names.contains(&"ffffffffffffffff.cwasm".to_string()));
    }

    #[test]
    fn a_command_of_the_game_cannot_be_registered() {
        let err = load("gameplay_give.wasm").err().expect("the load fails");
        assert_eq!(err, "/give is a command of the game");
    }

    #[test]
    fn the_uses_of_a_block_that_is_not_scripted_cannot_be_registered() {
        let err = load("gameplay_bad_use.wasm").err().expect("the load fails");
        assert_eq!(err, "on-use names stone, which is not behaviour: Scripted");
    }

    #[test]
    fn the_mobs_of_a_kind_of_the_game_cannot_be_thought_for() {
        let err = load("gameplay_bad_think.wasm")
            .err()
            .expect("the load fails");
        assert_eq!(err, "think names fox, which is not a kind of a pack");
    }

    #[test]
    fn a_command_of_another_mod_cannot_be_registered() {
        let dir = fixture("probe", "gameplay.wasm");
        let runtime = Runtime::new().unwrap();
        let taken = ["probe".to_string()];
        let err = Pack::load(
            &runtime,
            "probe",
            dir.parent().unwrap(),
            &ModLimits::default(),
            &taken,
            Terrain::of_seed(0, &WorldGenSettings::default()),
            None,
        )
        .err()
        .expect("the load fails");
        assert_eq!(err, "/probe is a command of another mod");
    }

    #[test]
    fn the_registry_is_closed_after_init() {
        let mut pack = load("gameplay.wasm").unwrap();
        assert_eq!(pack.commands, ["probe", "probe-open"]);
        let args = ["register".to_string()];
        let answer = pack.call(&mut ServerWorldMap::default(), "test", |gameplay, store| {
            gameplay.call_command(store, "probe", &args, 1)
        });

        assert!(answer.is_none());
        assert!(pack.disabled);
        assert_eq!(
            pack.notices[0].text,
            "Mod probe disabled: the registry is open during init only"
        );
        assert_eq!(
            pack.commands,
            ["probe", "probe-open"],
            "nothing was registered"
        );
    }

    fn count(pack: &mut Pack) -> Option<Result<String, String>> {
        pack.call(&mut ServerWorldMap::default(), "test", |gameplay, store| {
            gameplay.call_command(store, "probe", &["count".to_string()], 1)
        })
    }

    #[test]
    fn a_pack_over_the_budget_of_a_tick_goes_on_and_the_operators_are_warned() {
        let mut pack = load("gameplay.wasm").unwrap();
        let over = Duration::from_millis(pack.tick_ms + 5);
        assert_eq!(count(&mut pack), Some(Ok("1".to_string())));
        pack.used = over;

        let now = Instant::now();
        pack.end_tick(now);
        assert!(!pack.disabled);
        let texts: Vec<&str> = pack.notices.iter().map(|n| n.text.as_str()).collect();
        assert_eq!(texts, ["Mod probe took 25 ms in a tick, over its 20 ms"]);
        assert!(is_time_warning(texts[0]));
        let load = over_budget("probe", "init", Duration::from_millis(300), 200).unwrap();
        assert!(is_time_warning(&load), "{load}");
        assert!(!is_time_warning("Mod probe disabled: it panicked"));

        // not again within a minute, then again
        pack.used = over;
        pack.end_tick(now + Duration::from_secs(1));
        assert_eq!(pack.notices.len(), 1);
        pack.used = over;
        pack.end_tick(now + SLOW_WARNING_EVERY);
        assert_eq!(pack.notices.len(), 2);
        assert_eq!(count(&mut pack), Some(Ok("2".to_string())), "it still runs");
    }

    #[test]
    fn short_calls_within_the_budget_of_a_tick_go_on() {
        let mut pack = load("gameplay.wasm").unwrap();
        for _ in 0..100 {
            assert!(count(&mut pack).is_some());
        }
        assert!(!pack.disabled);
        pack.end_tick(Instant::now());
        assert_eq!(pack.used, Duration::ZERO, "a new tick, a new budget");
    }

    #[test]
    fn a_state_over_its_limit_is_refused_both_ways() {
        let mut pack = load("gameplay.wasm").unwrap();
        let mut world_map = ServerWorldMap::default();
        let state = pack.save_state(&mut world_map).unwrap();
        pack.state_bytes = state.len() - 1;

        let refused = format!(
            "its state is {} bytes, over the {} allowed",
            state.len(),
            state.len() - 1
        );
        assert_eq!(pack.save_state(&mut world_map), Err(refused.clone()));
        assert_eq!(pack.load_state(&mut world_map, &state), Err(refused));
        assert!(!pack.disabled, "a state too large leaves the mod running");
    }

    fn panic_on_save(pack: &mut Pack) {
        let args = ["panic-on-save".to_string()];
        let answer = pack.call(&mut ServerWorldMap::default(), "test", |gameplay, store| {
            gameplay.call_command(store, "probe", &args, 1)
        });
        assert_eq!(answer, Some(Ok("ok".to_string())));
    }

    /// What the disabling on a failed `save-state` rests on: wasmtime does not enter again an
    /// instance that trapped.
    #[test]
    fn an_instance_whose_save_state_trapped_cannot_be_called_again() {
        let mut pack = load("gameplay.wasm").unwrap();
        panic_on_save(&mut pack);
        let store = pack.store.get();
        assert!(pack.gameplay.call_save_state(&mut *store).is_err());

        let err = pack
            .gameplay
            .call_command(&mut *store, "probe", &["count".to_string()], 1)
            .expect_err("the instance is poisoned");
        assert_eq!(
            err.downcast_ref::<Trap>(),
            Some(&Trap::CannotEnterComponent),
            "{err:#}"
        );
    }

    #[test]
    fn a_save_state_that_fails_disables_the_pack_with_its_reason() {
        let mut pack = load("gameplay.wasm").unwrap();
        panic_on_save(&mut pack);

        let err = pack.save_state(&mut ServerWorldMap::default()).unwrap_err();

        assert!(
            err.starts_with("its save-state failed: probe panicked in save"),
            "{err}"
        );
        assert!(pack.disabled);
        assert_eq!(pack.notices[0].text, format!("Mod probe disabled: {err}"));
    }

    #[test]
    fn a_pack_slow_on_average_is_told_once() {
        let mut pack = load("gameplay.wasm").unwrap();
        pack.average_ms = 0.0;
        let now = Instant::now();
        for tick in 0..AVERAGE_TICKS * 2 {
            pack.call(&mut ServerWorldMap::default(), "test", |gameplay, store| {
                gameplay.call_command(store, "probe", &["count".to_string()], 1)
            });
            pack.end_tick(now + Duration::from_millis(50 * tick as u64));
        }
        assert_eq!(pack.notices.len(), 1, "once a minute at most");
        assert!(
            pack.notices[0].text.starts_with("Mod probe is slow: "),
            "{}",
            pack.notices[0].text
        );
    }

    #[test]
    fn a_mod_past_its_quotas_is_cut_and_the_operators_are_warned_once_a_minute() {
        use super::super::host::{MESSAGES_PER_TICK, TEXT_BYTES};
        let mut pack = load("gameplay.wasm").unwrap();
        // The quotas, not the time: a flood of 1000 took over the 20 ms of a tick, measured on
        // the wall clock, in the full suite on a loaded machine, which disabled the pack
        pack.tick_ms = 1000;
        let mut world_map = ServerWorldMap::default();
        let player = shared::players::Player::new(
            1,
            "steve".into(),
            bevy::math::Vec3::ZERO,
            Default::default(),
        );
        world_map.players.insert(1, player);
        let flood = |pack: &mut Pack, world_map: &mut ServerWorldMap| {
            let args = ["flood".to_string(), "1000".to_string()];
            pack.call(world_map, "test", |gameplay, store| {
                gameplay.call_command(store, "probe", &args, 1)
            })
        };
        let now = Instant::now();

        let answer = flood(&mut pack, &mut world_map).expect("it runs");
        assert_eq!(
            answer.map(|text| text.len()),
            Ok(2000),
            "cut by `run_command`"
        );
        let outbox = pack.take_outbox();
        assert_eq!(outbox.len(), MESSAGES_PER_TICK as usize);
        assert!(outbox.iter().all(|outgoing| match outgoing {
            Outgoing::Tell { text, .. } => text.len() <= TEXT_BYTES,
            Outgoing::Title { title, .. } => title.len() <= 256,
            Outgoing::Sound { volume, .. } => *volume == 0.0,
            _ => false,
        }));
        assert!(
            world_map.dropped_items.to_saved().is_empty(),
            "dropped at a NaN"
        );
        pack.end_tick(now);
        let told: Vec<&str> = pack.notices.iter().map(|n| n.text.as_str()).collect();
        assert_eq!(
            told,
            [
                "Mod probe went past its quota in a tick: 128 messages, 100 log lines; the rest \
              was dropped"
            ]
        );

        // the next tick, a new quota, and no warning within the minute
        flood(&mut pack, &mut world_map);
        assert_eq!(pack.take_outbox().len(), MESSAGES_PER_TICK as usize);
        pack.end_tick(now + Duration::from_secs(30));
        assert_eq!(pack.notices.len(), 1);
        flood(&mut pack, &mut world_map);
        pack.end_tick(now + Duration::from_secs(61));
        assert_eq!(pack.notices.len(), 2);
        assert!(!pack.disabled, "dropped, not disabled");
    }
}
