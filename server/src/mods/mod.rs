//! The mods of the packs (`docs/rfcs/wasm-mods.md`): the `gameplay.wasm` of each folder of
//! packs, a wasm component the server runs on its own thread, within a budget of memory, and
//! of time the operators are warned past (`ModLimits`). A mod reads and changes the world
//! through its imports (`crates/modapi/wit/modapi.wit`); what it asks of the network is sent
//! once the tick's calls are done (`flush_system`). A mod that traps (a panic, a refused
//! allocation) is disabled, and the operators are told; one that runs long never is. A `gameplay.wasm` saved again is loaded in place of the running one,
//! with its state, which is also kept with the world (`reload`).
//!
//! A pack's `worldgen.wasm` changes the chunks of its regions once the engine made them, on the
//! threads that generate them (`worldgen`).
//!
//! What a mod registered in its `init` is handed to it: the right clicks on its `Scripted`
//! blocks (`use_system`), the random ticks of its blocks and its timer (`tick_system`), the
//! mobs of its kinds, which it tells what to do (`think_system`, carried out by
//! `mob::scripted`), its commands and its places of `/locate` (`network::handlers`), the joins,
//! leaves, deaths and respawns of the players and the blocks they break and place
//! (`events_system`). The rules of the world it sets are the server's from the next tick
//! (`Mods::sync_rules`, in `flush_system`).

pub mod built;
mod capabilities;
pub use capabilities::PackCapabilities;
mod host;
mod maps;
mod movers;
mod network;
mod reload;
mod runtime;
pub use runtime::warm_compiled;
mod scenery;
#[doc(hidden)]
pub mod testing;
mod worldgen;

pub use maps::lay_maps_system;

use bevy::platform::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::commands::ModNames;
use shared::messages::{
    CameraShotView, ChatConversation, ModBossBarView, PlayerId, ReplayView, RoundHudView,
    RoundIntroView, RoundProgressView, RoundResultsView, RoundSeriesView, ServerToClientMessage,
    ShopView, WaitingRoomView, WatchedPlayerView,
};
use shared::players::blocks::{UsedBlock, UsedItem};
use shared::players::movement::is_terrain_loaded;
use shared::world::{BlockId, ItemId, MobIntent, MobKind};
use shared::GameServerConfig;

use crate::content::{operators, server_chat};
use crate::hub::PlaceAnswer;
use crate::init::ServerLobby;
use crate::init::ServerTime;
use crate::network::extensions::SendGameMessageExtension;
use crate::network::permissions::Permissions;
use crate::network::progression::progress_view;
use crate::network::transfer::{PendingTransfers, TransferRefused};
use crate::world::data::ServerWorldMap;
use crate::world::generation::WorldGenerator;
use crate::world::simulation::LoadedGenerator;
use crate::world::weather::send_to_players;
pub use host::{
    BUILD_ZONES, CELLS_PER_TICK, DROPPED_STACKS_PER_TICK, EFFECT_TICKS, FILL_CELLS,
    FIND_IN_BOX_CELLS, FIND_IN_BOX_RESULTS, FIND_NEAREST_RADIUS, FLOOD_REMOVE_CELLS, LANG_ARGS,
    LANG_ARG_BYTES, LANG_KEY_BYTES, LAUNCH_SPEED, LOG_LINES_PER_TICK, LOG_LINE_BYTES,
    MAP_CELLS_PER_TICK, MARKUP_BYTES, MESSAGES_PER_TICK, SOUND_NAME_BYTES, SOUND_RADIUS,
    SPAWNS_PER_TICK, TEXT_BYTES, TITLE_BYTES, WORLD_EXTENT,
};
use network::AnswerKind;
pub use network::{
    NetworkHandle, NetworkInstance, PLACE_RETRY_EVERY, PLACE_TRIES, REQUESTS_IN_FLIGHT,
};
pub use reload::{check, reload_mods_system, STATES_DIR};
pub use runtime::reserved_of;
use runtime::rustcraft::modapi::network::{
    Credit as WitCredit, GameInfo as WitGameInfo, GameStats as WitGameStats,
    LoadedGhost as WitLoadedGhost, NetworkProfile as WitProfile, QueueOutcome,
    SavedGhost as WitSavedGhost,
};
use runtime::rustcraft::modapi::types::{self as wit, BlockPos};
pub use runtime::{is_time_warning, ModLimits, Runtime};
use runtime::{BlockEvent, Intent, ItemUseEvent, MobUseEvent, MobView, TickEvent, UseEvent};
use runtime::{Outgoing, Pack, Terrain};
use rustcraft_protocol::api::{NetworkGameInfo, NetworkProfile, RealmAddress};
use rustcraft_protocol::netcode::decode_token;
use shared::players::game_mode::DeathCause;
use shared::players::Player;
use shared::world::{SkyWell, TerrainNoises, WorldGenSettings, WorldRules};
pub use worldgen::WorldgenMods;

/// The ticks between two calls of `think` (5 a second): on the ticks it divides.
pub const THINK_INTERVAL: u64 = 4;
/// How far from its mob, on each axis, a point of `walk-to` or `fly-to` may be, in blocks; a
/// farther one is brought back to it.
pub const INTENT_REACH: f32 = 128.0;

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

/// What the players did that the mods are told of (`registry.on-players`, `on-blocks`), queued
/// in `ServerWorldMap::mod_events` where it happens and handed to them by `events_system`. The
/// deaths need not be queued: `Mods::events` finds the players who died since its last call,
/// and the killer of one shot or struck by a player. A death queued names its killer (a blow of
/// a player, `simulation`), and is not told again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ModEvent {
    Joined(PlayerId),
    Left(PlayerId),
    Died {
        player: PlayerId,
        killer: Option<PlayerId>,
    },
    Respawned(PlayerId),
    /// `block` is the block that was at `pos`.
    BlockBroken {
        player: PlayerId,
        pos: IVec3,
        block: BlockId,
    },
    /// `block` is the block placed at `pos`.
    BlockPlaced {
        player: PlayerId,
        pos: IVec3,
        block: BlockId,
    },
}

/// The events of the tick for the mods, queued only while a mod that runs asks for their kind
/// (as `Mods::events` last saw).
#[derive(Default)]
pub struct ModEvents {
    pub queue: Vec<ModEvent>,
    /// Whether a mod gets the events of the players, and of the blocks.
    pub players: bool,
    pub blocks: bool,
    /// The items whose right clicks a mod gets (`registry.on-use-item`), which the simulation
    /// gives the players (`Player::scripted_items`).
    pub items: Vec<ItemId>,
    /// The kinds of mobs whose right clicks a mod gets (`registry.on-use-mob`), which the
    /// simulation queues in place of what the click does (`mob::combat::interact`).
    pub mobs: Vec<MobKind>,
}

impl ModEvents {
    /// Queues `event`, if a mod gets its kind.
    pub fn push(&mut self, event: ModEvent) {
        let wanted = match event {
            ModEvent::BlockBroken { .. } | ModEvent::BlockPlaced { .. } => self.blocks,
            _ => self.players,
        };
        if wanted {
            self.queue.push(event);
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
    /// The packs of `packs_dir` whose mods run, by folder name or id: every one when `None`. A
    /// pack the world has off (`shared::ActiveFeatures::enabled_packs`) loads neither its
    /// gameplay nor its worldgen, and stays unloaded across a reload.
    enabled_packs: Option<Vec<String>>,
    /// The network packs the server runs beside them (`--network-pack`), by name and folder.
    network: Vec<(String, PathBuf)>,
    /// The folder of the world, whose `mods/` holds the states of the packs, once they were
    /// read from it (`load_states`).
    world_dir: Option<PathBuf>,
    limits: ModLimits,
    packs: Vec<Pack>,
    /// What is to be told and is not a pack's: the packs that could not be loaded.
    notices: Vec<Notice>,
    now: u64,
    /// The seed of the world, its settings, and its generator once made, whose ground the
    /// mods read.
    seed: u32,
    settings: WorldGenSettings,
    generator: Option<Arc<WorldGenerator>>,
    /// The commands and places of the mods the players were last told of (`names`).
    told_names: ModNames,
    /// The worldgen mods of the generator, once the server made it with some.
    worldgen: Option<Arc<WorldgenMods>>,
    /// Their sky wells, as they were loaded or last reloaded, sent to the players who join.
    sky_wells: Vec<SkyWell>,
    /// Their vault and the bodies they declare, kept and sent as the sky wells.
    vault: Option<shared::world::Vault>,
    bodies: Vec<shared::world::DeclaredBody>,
    solar: Option<shared::world::Solar>,
    /// The rules of the world as the server last had them (`sync_rules`), which a new instance
    /// reads.
    rules: WorldRules,
    /// The players whose death the mods were told of, until they respawn or leave.
    dead: std::collections::HashSet<PlayerId>,
    /// The side panel each player was last sent (`set-sidebar`), its title and lines: one the
    /// same is not sent again. Forgotten when the player leaves.
    sidebars: HashMap<PlayerId, (String, Vec<String>)>,
    /// The waiting room each player was last sent (`set-waiting-room`), likewise.
    waiting_rooms: HashMap<PlayerId, WaitingRoomView>,
    /// The intro card, the bar at the top and the results of a round each player was last sent
    /// (`set-round-intro`, `set-round-hud`, `set-round-results`), likewise.
    ceremonies: Ceremonies,
    /// The link to the hub of a server of the official network, which the imports `network`
    /// reach; none elsewhere, where they answer `unavailable`.
    hub: Option<NetworkHandle>,
    /// The players the hub gave no place because their group's leader alone takes it into a
    /// game, for `network::party` to tell them in their language.
    pub party_refusals: Vec<PlayerId>,
    /// How the last round reported made each player progress, as the hub credited it: the
    /// results of the round sent to the player show it, until they are taken away.
    progress: HashMap<PlayerId, RoundProgressView>,
    /// The players whose group a mod asked a Game Night for (`network.start-night`), for
    /// `network::party` to ask the hub as their `/night`.
    pub night_asks: Vec<PlayerId>,
    /// The screens a mod opened for a player (`network.open-screen`), for `network::party` to
    /// ask the hub as their commands: `profile` or `workshop` (`host::SCREENS`).
    pub screen_asks: Vec<(PlayerId, String)>,
    /// The plinths of the Hall of Records a mod set last (`network.set-hall`), until
    /// `network::party` takes them.
    pub hall: Option<Vec<HallPlinth>>,
    /// What the mods have the clients draw (`scenery`), sent to the players who join and as it
    /// changes.
    scenery: scenery::Scenery,
    /// The messages of the chat since the last `events`, by their author, for the packs that
    /// asked for them (`registry.on-chat`).
    heard: Vec<(PlayerId, String)>,
}

/// A plinth of the Hall of Records: where the feet of its statue stand, the way it looks (in
/// radians, as `GhostFrame::yaw`), and what it shows.
#[derive(Clone, Debug, PartialEq)]
pub struct HallPlinth {
    pub at: Vec3,
    pub yaw: f32,
    pub slot: HallSlot,
}

/// What a plinth of the Hall shows: the record of the game of this id, or the player crowned
/// by a Game Night of this rank, from 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HallSlot {
    Record(String),
    Crown(u32),
}

impl Mods {
    /// Whether a mod made `player` a spectator, who watches the round of a mini-game
    /// (`set-spectating`).
    pub fn is_spectating(&self, player: PlayerId) -> bool {
        self.ceremonies.spectating.contains_key(&player)
    }

    /// Loads the mod of every pack of `packs_dir`, a folder of packs, in the order of their
    /// names: each folder with a `gameplay.wasm`. A pack that fails to load, or that has the
    /// sources of a mod (`mod/Cargo.toml`) and no `gameplay.wasm`, is told to the operators.
    /// `None` runs no mod. Their `init` reads the ground of the world of the seed 0 and the
    /// default settings (`start_with`).
    pub fn start(packs_dir: Option<&Path>, limits: ModLimits) -> Self {
        Self::start_with(packs_dir, limits, 0, &WorldGenSettings::default())
    }

    /// `start`, for the world of `seed` and `settings`: the `init` of a gameplay reads its
    /// ground.
    pub fn start_with(
        packs_dir: Option<&Path>,
        limits: ModLimits,
        seed: u32,
        settings: &WorldGenSettings,
    ) -> Self {
        Self::start_with_network(packs_dir, &[], limits, seed, settings)
            .expect("no network pack to clash with")
    }

    /// `start_with`, and the mods of the network packs `network`, by name and folder, among
    /// those of the packs: a network pack is a pack like the others, but for where it is
    /// (`games/`, never read but by `--network-pack`). Fails when one has the name of a
    /// pack of the content.
    pub fn start_with_network(
        packs_dir: Option<&Path>,
        network: &[(String, PathBuf)],
        limits: ModLimits,
        seed: u32,
        settings: &WorldGenSettings,
    ) -> Result<Self, String> {
        Self::start_on_network(packs_dir, network, None, limits, seed, settings)
    }

    /// `start_with_network`, on a server of the official network whose link to its hub is
    /// `hub`: the mods reach it through `network`, from their `init` on.
    pub fn start_on_network(
        packs_dir: Option<&Path>,
        network: &[(String, PathBuf)],
        hub: Option<NetworkHandle>,
        limits: ModLimits,
        seed: u32,
        settings: &WorldGenSettings,
    ) -> Result<Self, String> {
        Self::start_selected_on_network(packs_dir, None, network, hub, limits, seed, settings)
    }

    /// `start_on_network`, running the mods of the packs of `packs_dir` that `enabled_packs`
    /// names only (by folder name or id), every one when `None`: a pack left out loads neither
    /// its `gameplay.wasm` nor its `worldgen.wasm`, now or on a reload. The base game's folder
    /// (`CORE_PACK`) and the network packs are always among them.
    pub fn start_selected_on_network(
        packs_dir: Option<&Path>,
        enabled_packs: Option<Vec<String>>,
        network: &[(String, PathBuf)],
        hub: Option<NetworkHandle>,
        limits: ModLimits,
        seed: u32,
        settings: &WorldGenSettings,
    ) -> Result<Self, String> {
        let content_packs = packs_dir.map(pack_folders).unwrap_or_default();
        if let Some((name, _)) = network
            .iter()
            .find(|(name, _)| content_packs.iter().any(|(pack, _)| pack == name))
        {
            return Err(format!(
                "The network pack {name} has the name of a pack of the content"
            ));
        }
        let mut mods = Self {
            runtime: None,
            packs_dir: packs_dir.map(Path::to_path_buf),
            enabled_packs,
            network: network.to_vec(),
            world_dir: None,
            limits,
            packs: Vec::new(),
            notices: Vec::new(),
            now: 0,
            seed,
            settings: settings.clone(),
            generator: None,
            told_names: ModNames::default(),
            worldgen: None,
            sky_wells: Vec::new(),
            vault: None,
            bodies: Vec::new(),
            solar: None,
            rules: WorldRules::default(),
            dead: Default::default(),
            sidebars: HashMap::new(),
            waiting_rooms: HashMap::new(),
            ceremonies: Ceremonies::default(),
            party_refusals: Vec::new(),
            progress: HashMap::new(),
            night_asks: Vec::new(),
            screen_asks: Vec::new(),
            hall: None,
            scenery: scenery::Scenery::default(),
            heard: Vec::new(),
            hub,
        };
        for (name, dir) in mods.folders() {
            // a component older than its sources may run, and do what they no longer say
            for file in built::COMPONENTS {
                if dir.join(file).is_file() {
                    if let Err(stale) = built::check_component(&dir, file) {
                        warn!("{stale}");
                    }
                }
            }
            if dir.join("gameplay.wasm").is_file() {
                match mods.load_pack(&name, &dir) {
                    Ok(()) => info!("Mod {name} loaded"),
                    Err(reason) => mods.notices.push(Notice::operators(format!(
                        "Mod {name} not loaded: {reason}"
                    ))),
                }
            } else if !dir.join("worldgen.wasm").is_file()
                && dir.join("mod").join("Cargo.toml").is_file()
            {
                mods.notices.push(Notice::operators(format!(
                    "Mod {name} is not built: run just build-mods {name}"
                )));
            }
        }
        mods.told_names = mods.names();
        Ok(mods)
    }

    /// Whether this server plays a game of the bench (`crate::bench`).
    pub fn bench(&self) -> bool {
        self.hub.as_ref().is_some_and(NetworkHandle::bench)
    }

    /// The folder of each pack, of the content and of the network, in the order of their names:
    /// of the content, those `enabled_packs` names only.
    fn folders(&self) -> Vec<(String, PathBuf)> {
        let mut folders: Vec<(String, PathBuf)> = self
            .packs_dir
            .as_deref()
            .map(pack_folders)
            .unwrap_or_default()
            .into_iter()
            .filter(|(name, _)| self.runs_pack(name))
            .collect();
        folders.extend(self.network.iter().cloned());
        folders.sort();
        folders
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
        let taken: Vec<String> = self
            .packs
            .iter()
            .filter(|pack| pack.name != name && !pack.disabled)
            .flat_map(|pack| pack.commands.iter().cloned())
            .collect();
        let terrain = self.terrain();
        let runtime = self.runtime.as_ref().expect("made above");
        let hub = self.hub.clone();
        let mut pack = Pack::load(runtime, name, dir, &self.limits, &taken, terrain, hub)?;
        pack.set_now(self.now);
        pack.set_rules(self.rules);
        Ok(pack)
    }

    /// The ground the mods read: the generator's once the server made it, else that of the
    /// seed and the settings of the world.
    fn terrain(&self) -> Terrain {
        match &self.generator {
            Some(generator) => Terrain::new(
                self.seed,
                generator.terrain().clone(),
                generator.underground().bottom(),
                reserved_of(generator),
            ),
            None => Terrain::of_seed(self.seed, &self.settings),
        }
    }

    /// The worldgen mods of the generator whose ground is `terrain`, of the world of `seed`,
    /// whose lowest height is `bottom` and whose unique structures fill `reserved` (`reserved_of`):
    /// the `worldgen.wasm` of each pack of the folder of packs. Their sky wells are kept
    /// (`sky_wells`).
    /// `None` when there is no folder of packs; none yet when no pack has one, so that a
    /// `worldgen.wasm` built later is loaded by a reload. A pack whose worldgen cannot be
    /// loaded is told to the operators. A `worldgen.wasm` saved again replaces its mod
    /// (`reload_all`).
    pub fn worldgen(
        &mut self,
        terrain: Arc<TerrainNoises>,
        seed: u32,
        bottom: i32,
        reserved: Vec<(IVec3, IVec3)>,
    ) -> Option<Arc<WorldgenMods>> {
        self.worldgen = None;
        self.sky_wells = Vec::new();
        self.vault = None;
        self.bodies = Vec::new();
        self.solar = None;
        if self.packs_dir.is_none() && self.network.is_empty() {
            return None;
        }
        let packs = self.worldgen_files();
        if self.runtime.is_none() {
            match Runtime::new() {
                Ok(runtime) => self.runtime = Some(runtime),
                Err(reason) => {
                    for (name, _) in &packs {
                        let text = format!("Mod {name} not loaded: {reason}");
                        self.notices.push(Notice::operators(text));
                    }
                    return None;
                }
            }
        }
        let runtime = self.runtime.as_ref().expect("made above");
        let (worldgen, notices) = WorldgenMods::load(
            runtime,
            &packs,
            terrain,
            seed,
            bottom,
            reserved,
            &self.limits,
        );
        self.notices.extend(notices);
        self.sky_wells = worldgen.sky_wells();
        self.vault = worldgen.vault();
        self.bodies = worldgen.bodies();
        self.solar = worldgen.solar();
        self.worldgen = Some(worldgen.clone());
        Some(worldgen)
    }

    /// The sky wells of the worldgen mods, as they were loaded or last reloaded: none before
    /// `worldgen`.
    /// Everything the mods have the clients draw, as the changes that set it: what a player who
    /// joins is sent (`ServerToClientMessage::Scenery`).
    pub fn scenery(&self) -> Vec<shared::messages::SceneryChange> {
        self.scenery.snapshot()
    }

    pub fn sky_wells(&self) -> Vec<SkyWell> {
        self.sky_wells.clone()
    }

    /// The vault of the worldgen mods (`WorldgenMods::vault`), as they were loaded or last
    /// reloaded: none before `worldgen`.
    pub fn vault(&self) -> Option<shared::world::Vault> {
        self.vault
    }

    /// The bodies the worldgen mods declare (`WorldgenMods::bodies`), as they were loaded or
    /// last reloaded: none before `worldgen`.
    pub fn declared_bodies(&self) -> Vec<shared::world::DeclaredBody> {
        self.bodies.clone()
    }

    /// The solar system of the worldgen mods (`WorldgenMods::solar`), as they were loaded or
    /// last reloaded: none before `worldgen`.
    pub fn solar(&self) -> Option<shared::world::Solar> {
        self.solar.clone()
    }

    /// Gives `chunks` what the worldgen mods declare, as they were loaded or last reloaded: the
    /// columns of their sky wells, their zones, their vault, and their bodies and planets beside
    /// the sky islets `chunks` has.
    pub fn set_worldgen_on(&self, chunks: &mut shared::world::ChunkMap) {
        chunks.set_wells(shared::world::WellColumns::of(&self.sky_wells));
        chunks.set_zones(shared::world::sky_wells::zones_of(&self.sky_wells));
        chunks.set_vault(self.vault);
        chunks.set_bodies(
            chunks
                .bodies()
                .clone()
                .with_declared(self.bodies.clone())
                .with_solar(self.solar.clone()),
        );
    }

    /// The `worldgen.wasm` of each pack of the folder of packs that has one, by pack. On a
    /// server of the official network, those of its packs only: its worlds are void, made by
    /// the worldgen of its game, and that of a content pack (the Abyss's, 1.3 s to load on the
    /// official server's one processor, and its sky well sent to each player) has nothing to
    /// make there.
    fn worldgen_files(&self) -> Vec<(String, PathBuf)> {
        let folders = if self.network.is_empty() {
            self.folders()
        } else {
            self.network.clone()
        };
        folders
            .into_iter()
            .map(|(name, dir)| (name, dir.join("worldgen.wasm")))
            .filter(|(_, wasm)| wasm.is_file())
            .collect()
    }

    /// Puts `pack` in place of the instance of the same pack, or beside the others, in the
    /// order of their names.
    fn put_pack(&mut self, pack: Pack) {
        // the scenery of the instance it replaces goes, but for what its own outbox sets again
        self.scenery.replace_pack(&pack.name);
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
        let answer = pack.call(world_map, "command", |gameplay, store| {
            gameplay.call_command(store, name, &args, player)
        });
        Some(match answer {
            Some(Ok(text) | Err(text)) => host::cut(text, TEXT_BYTES),
            None => String::new(),
        })
    }

    /// Hands the right click `used` of `player` on a `Scripted` block to the pack that
    /// registered the block with `on-use`. Nothing happens when the block is gone, or when no
    /// pack that runs registered it: its pack is disabled or absent.
    pub fn use_block(&mut self, player: PlayerId, used: UsedBlock, world_map: &mut ServerWorldMap) {
        let Some(block) = world_map.chunks.get_block(used.pos).map(|block| block.id) else {
            return;
        };
        let Some(pack) = self
            .packs
            .iter_mut()
            .find(|pack| !pack.disabled && pack.uses.contains(&block))
        else {
            return;
        };
        let held = world_map
            .players
            .get(&player)
            .and_then(|player| player.inventory.in_hand(used.slot))
            .map(|held| held.item.index() as u16);
        let event = UseEvent {
            pos: block_pos(used.pos),
            block: block.index() as u16,
            player,
            held,
        };
        pack.call(world_map, "use_block", |gameplay, store| {
            gameplay.call_use_block(store, event)
        });
    }

    /// Hands the right click `used` of `player` with an item of a mod to the first pack that
    /// runs and registered the item with `on-use-item`, unless the item recharges for the
    /// player (`players.set-cooldown`).
    pub fn use_item(&mut self, player: PlayerId, used: UsedItem, world_map: &mut ServerWorldMap) {
        if world_map
            .mod_cooldowns
            .get(&(player, used.item))
            .is_some_and(|&end| end > self.now)
        {
            return;
        }
        let Some(pack) = self
            .packs
            .iter_mut()
            .find(|pack| !pack.disabled && pack.used_items.contains(&used.item))
        else {
            return;
        };
        let event = ItemUseEvent {
            player,
            item: used.item.index() as u16,
            target: used.target.map(block_pos),
            against: used.against.map(block_pos),
        };
        pack.call(world_map, "use_item", |gameplay, store| {
            gameplay.call_use_item(store, event)
        });
    }

    /// Hands the right click of `player` on the mob `mob` to the first pack that runs and
    /// registered its kind with `on-use-mob`. Nothing happens when the mob is gone.
    pub fn use_mob(
        &mut self,
        player: PlayerId,
        mob: shared::world::MobId,
        world_map: &mut ServerWorldMap,
    ) {
        let Some(kind) = world_map.mobs.get(&mob).map(|mob| mob.kind) else {
            return;
        };
        let Some(pack) = self
            .packs
            .iter_mut()
            .find(|pack| !pack.disabled && pack.used_mobs.contains(&kind))
        else {
            return;
        };
        let event = MobUseEvent {
            player,
            mob: wit_mob_id(mob),
            kind: kind.index() as u16,
        };
        pack.call(world_map, "use_mob", |gameplay, store| {
            gameplay.call_use_mob(store, event)
        });
    }

    /// Whether a pack that runs registered the random ticks of `id` (`on-random-tick`).
    pub fn ticks_block(&self, id: BlockId) -> bool {
        self.packs
            .iter()
            .any(|pack| !pack.disabled && pack.random_ticks.contains(&id))
    }

    /// Hands each pack that runs the random ticks of `cells` whose block it registered, in one
    /// call, when there are any.
    pub fn random_ticks(&mut self, cells: &[(IVec3, BlockId)], world_map: &mut ServerWorldMap) {
        for pack in self.packs.iter_mut().filter(|pack| !pack.disabled) {
            let events: Vec<TickEvent> = cells
                .iter()
                .filter(|(_, block)| pack.random_ticks.contains(block))
                .map(|&(pos, block)| TickEvent {
                    pos: block_pos(pos),
                    block: block.index() as u16,
                })
                .collect();
            if events.is_empty() {
                continue;
            }
            pack.call(world_map, "random_ticks", |gameplay, store| {
                gameplay.call_random_ticks(store, &events)
            });
        }
    }

    /// Calls the `tick` of each pack that runs whose `every` divides `now`, the server's tick.
    pub fn tick(&mut self, now: u64, world_map: &mut ServerWorldMap) {
        for pack in self.packs.iter_mut().filter(|pack| !pack.disabled) {
            if pack
                .every
                .is_some_and(|every| now.is_multiple_of(u64::from(every)))
            {
                pack.call(world_map, "tick", |gameplay, store| {
                    gameplay.call_tick(store, now)
                });
            }
        }
    }

    /// On the ticks `THINK_INTERVAL` divides, hands each pack that runs the mobs of each kind it
    /// registered with `think` whose ground is loaded, in one call per kind when there are any,
    /// and stores what it tells each of them to do in `ServerMob::intent`. An id of the answer
    /// that is of no mob of the kind is ignored. A mob of a pack kind no pack that runs
    /// thinks for, its pack disabled or absent, stands.
    pub fn think(&mut self, now: u64, world_map: &mut ServerWorldMap) {
        if !now.is_multiple_of(THINK_INTERVAL) {
            return;
        }
        // the pack that thinks for each kind: the first by name that registered it
        let mut thinker: HashMap<MobKind, usize> = HashMap::new();
        for (index, pack) in self.packs.iter().enumerate() {
            if !pack.disabled {
                for &kind in &pack.thinks {
                    thinker.entry(kind).or_insert(index);
                }
            }
        }
        let mut views: HashMap<MobKind, Vec<MobView>> = HashMap::new();
        let ServerWorldMap {
            mobs,
            chunks,
            awake_mobs,
            ..
        } = world_map;
        // Only the awake mobs think (`mob::sleep`)
        awake_mobs.for_each_mut(mobs, |id, mob| {
            if !mob.kind.is_scripted() {
                return;
            }
            if !thinker.contains_key(&mob.kind) {
                mob.intent = MobIntent::Stand;
                return;
            }
            if !mob.position.is_finite() || !is_terrain_loaded(mob.position, chunks) {
                return;
            }
            views.entry(mob.kind).or_default().push(MobView {
                id: wit_mob_id(id),
                position: wit::Vec3 {
                    x: mob.position.x,
                    y: mob.position.y,
                    z: mob.position.z,
                },
                health: mob.max_health().saturating_sub(mob.damage),
                on_ground: mob.on_ground,
            });
        });
        for (index, pack) in self.packs.iter_mut().enumerate() {
            // a few kinds, copied so that the pack can be called
            for kind in pack.thinks.clone() {
                if thinker.get(&kind) != Some(&index) {
                    continue;
                }
                let Some(views) = views.get(&kind) else {
                    continue;
                };
                let number = kind.index() as u16;
                let Some(answer) = pack.call(world_map, "think", |gameplay, store| {
                    gameplay.call_think(store, number, views)
                }) else {
                    break;
                };
                for (id, intent) in answer {
                    let Some(mob) = world_map.mobs.get_mut(&host::mob_id(id)) else {
                        continue;
                    };
                    if mob.kind != kind {
                        continue;
                    }
                    if let Some(intent) = mob_intent(intent, mob.position) {
                        mob.intent = intent;
                    }
                }
            }
        }
    }

    /// Asks the pack that registered the place `place` for the one nearest to `from`: `None`
    /// when no pack that runs has the place, `Some(None)` when its pack found none (or failed,
    /// or answered a place past `WORLD_EXTENT`).
    pub fn locate(
        &mut self,
        place: &str,
        from: IVec3,
        world_map: &mut ServerWorldMap,
    ) -> Option<Option<IVec3>> {
        let pack = self
            .packs
            .iter_mut()
            .find(|pack| !pack.disabled && pack.places.iter().any(|known| known == place))?;
        let found = pack.call(world_map, "locate", |gameplay, store| {
            gameplay.call_locate(store, place, block_pos(from))
        });
        Some(found.flatten().and_then(host::in_world))
    }

    /// Whether `name` is a command of a mod that runs that every player may run
    /// (`command-for-all`).
    pub fn is_open_command(&self, name: &str) -> bool {
        self.packs
            .iter()
            .any(|pack| !pack.disabled && pack.open_commands.iter().any(|open| open == name))
    }

    /// Hands the events of `world_map.mod_events`, in the order they came, and the deaths since
    /// the last call, to the packs that run and asked for them, then says which kinds of
    /// events are to be queued from now on.
    pub fn events(&mut self, world_map: &mut ServerWorldMap) {
        let (players, _) = self.wanted_events();
        let queue = std::mem::take(&mut world_map.mod_events.queue);
        let mut events = Vec::with_capacity(queue.len());
        for event in queue {
            match event {
                ModEvent::Joined(player) => {
                    // a player saved dead is not told dying again
                    if world_map.players.get(&player).is_some_and(Player::is_dead) {
                        self.dead.insert(player);
                    } else {
                        self.dead.remove(&player);
                    }
                    events.push(event);
                }
                ModEvent::Left(player) => {
                    self.dead.remove(&player);
                    events.push(event);
                }
                ModEvent::Died { player, .. } => {
                    if self.dead.insert(player) {
                        events.push(event);
                    }
                }
                ModEvent::Respawned(player) => {
                    // dead and back within a tick
                    if !self.dead.remove(&player) {
                        events.push(ModEvent::Died {
                            player,
                            killer: None,
                        });
                    }
                    events.push(event);
                }
                _ => events.push(event),
            }
        }
        if players {
            let mut died: Vec<ModEvent> = world_map
                .players
                .values()
                .filter(|player| player.is_dead() && !self.dead.contains(&player.id))
                .map(|player| ModEvent::Died {
                    player: player.id,
                    killer: killer_of(player),
                })
                .collect();
            died.sort_by_key(|event| match event {
                ModEvent::Died { player, .. } => *player,
                _ => 0,
            });
            for event in &died {
                if let ModEvent::Died { player, .. } = event {
                    self.dead.insert(*player);
                }
            }
            events.extend(died);
        } else {
            self.dead.clear();
        }
        for event in events {
            self.deliver(event, world_map);
        }
        for (player, message) in std::mem::take(&mut self.heard) {
            for pack in self
                .packs
                .iter_mut()
                .filter(|pack| pack.chat && !pack.disabled)
            {
                let message = message.clone();
                pack.call(world_map, "chat", |gameplay, store| {
                    gameplay.call_chat(store, player, &message)
                });
            }
        }
        self.mark_events(&mut world_map.mod_events);
    }

    /// `player`, a player or a bot, said `message` to everyone in the chat: the packs that asked
    /// for it (`registry.on-chat`) are told at their next `events`.
    pub fn heard(&mut self, player: PlayerId, message: &str) {
        if self.packs.iter().any(|pack| pack.chat && !pack.disabled) {
            self.heard.push((player, message.to_string()));
        }
    }

    /// Whether a pack that runs gets the events of the players, and of the blocks.
    fn wanted_events(&self) -> (bool, bool) {
        let running = || self.packs.iter().filter(|pack| !pack.disabled);
        (
            running().any(|pack| pack.players),
            running().any(|pack| pack.blocks),
        )
    }

    /// Says in `events` which kinds of events are to be queued: those the packs that run get.
    /// Called once the packs are loaded, before the first player joins, then by each `events`.
    pub fn mark_events(&self, events: &mut ModEvents) {
        (events.players, events.blocks) = self.wanted_events();
        let items = self.used_items();
        if events.items != items {
            events.items = items;
        }
        let mobs = self.used_mobs();
        if events.mobs != mobs {
            events.mobs = mobs;
        }
    }

    /// The kinds of mobs whose right clicks a pack that runs gets, in the order of their
    /// numbers.
    fn used_mobs(&self) -> Vec<MobKind> {
        let mut kinds: Vec<MobKind> = self
            .packs
            .iter()
            .filter(|pack| !pack.disabled)
            .flat_map(|pack| pack.used_mobs.iter().copied())
            .collect();
        kinds.sort_by_key(|kind| kind.index());
        kinds.dedup();
        kinds
    }

    /// The items whose right clicks a pack that runs gets, in the order of their numbers.
    fn used_items(&self) -> Vec<ItemId> {
        let mut items: Vec<ItemId> = self
            .packs
            .iter()
            .filter(|pack| !pack.disabled)
            .flat_map(|pack| pack.used_items.iter().copied())
            .collect();
        items.sort_by_key(|item| item.index());
        items.dedup();
        items
    }

    /// Hands `event` to each pack that runs and asked for its kind.
    fn deliver(&mut self, event: ModEvent, world_map: &mut ServerWorldMap) {
        let block_event = |player: PlayerId, pos: IVec3, block: BlockId| BlockEvent {
            pos: block_pos(pos),
            block: block.index() as u16,
            player,
        };
        for pack in self.packs.iter_mut().filter(|pack| !pack.disabled) {
            match event {
                ModEvent::Joined(player) if pack.players => {
                    pack.call(world_map, "player_joined", |gameplay, store| {
                        gameplay.call_player_joined(store, player)
                    });
                }
                ModEvent::Left(player) if pack.players => {
                    pack.call(world_map, "player_left", |gameplay, store| {
                        gameplay.call_player_left(store, player)
                    });
                }
                ModEvent::Died { player, killer } if pack.players => {
                    pack.call(world_map, "player_died", |gameplay, store| {
                        gameplay.call_player_died(store, player, killer)
                    });
                }
                ModEvent::Respawned(player) if pack.players => {
                    pack.call(world_map, "player_respawned", |gameplay, store| {
                        gameplay.call_player_respawned(store, player)
                    });
                }
                ModEvent::BlockBroken { player, pos, block } if pack.blocks => {
                    let event = block_event(player, pos, block);
                    pack.call(world_map, "block_broken", |gameplay, store| {
                        gameplay.call_block_broken(store, event)
                    });
                }
                ModEvent::BlockPlaced { player, pos, block } if pack.blocks => {
                    let event = block_event(player, pos, block);
                    pack.call(world_map, "block_placed", |gameplay, store| {
                        gameplay.call_block_placed(store, event)
                    });
                }
                _ => {}
            }
        }
    }

    /// Applies to `rules`, the server's, the changes the mods asked for since the last call, in
    /// the order of the packs and of their calls; then the mods read `rules`, with the changes
    /// of the operators (`/gamerule`) too.
    pub fn sync_rules(&mut self, rules: &mut WorldRules) {
        for pack in &mut self.packs {
            for (name, value) in pack.take_rule_sets() {
                if rules.get(name) != Some(value) {
                    info!("Mod {} set the rule {name} to {value}", pack.name);
                }
                rules.set(name, value);
            }
            for (name, value) in pack.take_number_sets() {
                if rules.get_number(name) != Some(value) {
                    info!("Mod {} set the rule {name} to {value}", pack.name);
                }
                rules.set_number(name, value);
            }
            for (name, value) in pack.take_choice_sets() {
                if rules.get_choice(name) != Some(value) {
                    info!("Mod {} set the rule {name} to {value}", pack.name);
                }
                rules.set_choice(name, value);
            }
        }
        self.rules = *rules;
        for pack in &mut self.packs {
            pack.set_rules(*rules);
        }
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

    /// The commands and the places of `/locate` of the mods that run, each in alphabetical
    /// order, as the players are told them.
    pub fn names(&self) -> ModNames {
        let mut places: Vec<String> = self
            .packs
            .iter()
            .filter(|pack| !pack.disabled)
            .flat_map(|pack| pack.places.iter().cloned())
            .collect();
        places.sort();
        places.dedup();
        let usages = self
            .packs
            .iter()
            .filter(|pack| !pack.disabled)
            .flat_map(|pack| pack.usages.clone())
            .collect();
        ModNames {
            commands: self.command_names(),
            usages,
            places,
            used_items: self.used_items(),
        }
    }

    /// Whether the mods of the pack of the content in the folder `name` may run: it is the
    /// base game's, or `enabled_packs` names it (by folder name or by the id of its manifest),
    /// or there is no selection.
    fn runs_pack(&self, name: &str) -> bool {
        let Some(enabled) = &self.enabled_packs else {
            return true;
        };
        name == shared::content::manifest::CORE_PACK
            || enabled.iter().any(|id| id == name)
            || self.packs_dir.as_deref().is_some_and(|dir| {
                shared::content::PackManifest::load(&dir.join(name))
                    .ok()
                    .flatten()
                    .is_some_and(|manifest| enabled.contains(&manifest.id))
            })
    }

    /// The packs of the content whose mods may run, by folder name or id, every one when
    /// `None` (`start_selected_on_network`).
    pub fn enabled_packs(&self) -> Option<&[String]> {
        self.enabled_packs.as_deref()
    }

    /// The mods loaded, by pack, in the order of their names, and whether each was disabled
    /// (a call trapped, or ran out of its budget once too often).
    pub fn loaded_packs(&self) -> Vec<(&str, bool)> {
        self.packs
            .iter()
            .map(|pack| (pack.name.as_str(), pack.disabled))
            .collect()
    }

    /// Whether the mod of `pack` was disabled.
    pub fn is_disabled(&self, pack: &str) -> bool {
        self.packs
            .iter()
            .any(|known| known.name == pack && known.disabled)
    }

    /// The lines the mods told the players, the titles and the lines over the hotbar they showed
    /// them since the last call, in order, for the tests of a pack: each a player and its text (a
    /// title, its title then its line; a plain text as a key without arguments; an empty one takes
    /// a title or a line away). Taken out of what the server's flush would send.
    pub fn take_told(&mut self) -> Vec<(PlayerId, shared::messages::LangText)> {
        self.packs.iter_mut().flat_map(Pack::take_told).collect()
    }

    /// The replays the mods asked each player to play since the last call, in order, for the
    /// tests of a pack: their windows in the server's ticks, before the flush makes them those
    /// of the real-time clock. Taken out of what the server's flush would send.
    pub fn take_replays(&mut self) -> Vec<(PlayerId, Option<ReplayView>)> {
        self.packs.iter_mut().flat_map(Pack::take_replays).collect()
    }

    /// The verdicts of the results the mods showed the players since the last call, in order,
    /// for the tests of a pack. Taken out of what the server's flush would send.
    pub fn take_verdicts(&mut self) -> Vec<(PlayerId, shared::messages::RoundVerdict)> {
        self.packs
            .iter_mut()
            .flat_map(Pack::take_verdicts)
            .collect()
    }

    /// What is to be told, in the order it happened.
    pub fn take_notices(&mut self) -> Vec<Notice> {
        let mut notices = std::mem::take(&mut self.notices);
        for pack in &mut self.packs {
            notices.append(&mut pack.notices);
        }
        if let Some(worldgen) = &self.worldgen {
            notices.extend(worldgen.take_notices());
        }
        notices
    }

    /// Sets the ground the mods read: the seed of the world, and its generator once the server
    /// made it.
    pub(crate) fn set_terrain(&mut self, seed: u32, generator: Option<&Arc<WorldGenerator>>) {
        self.seed = seed;
        self.generator = generator.cloned();
        for at in 0..self.packs.len() {
            let terrain = self.terrain();
            self.packs[at].set_terrain(terrain);
        }
    }

    /// Sets the server's tick, which the mods read: the server's, before the calls of each
    /// tick, or a test's.
    pub fn set_now(&mut self, now: u64) {
        self.now = now;
        for pack in &mut self.packs {
            pack.set_now(now);
        }
    }

    /// Keeps the week of the season of the last config of the realm (`network.season`).
    pub fn set_season(&self, season: Option<rustcraft_protocol::api::SeasonWeek>) {
        if let Some(hub) = &self.hub {
            hub.set_season(season);
        }
    }

    /// Hands the answers of the hub come since the last call to the packs that asked: a place
    /// found sends its player there (`transfers`), then the pack is told, if it registered
    /// `on-network`. The places asked for the players gone are forgotten first.
    pub fn network_answers(
        &mut self,
        world_map: &mut ServerWorldMap,
        transfers: &mut PendingTransfers,
    ) {
        let Some(handle) = self.hub.clone() else {
            return;
        };
        handle.forget_gone(|player| world_map.players.contains_key(&player));
        for answer in handle.take_answers() {
            let call = match answer.kind {
                AnswerKind::Place {
                    player,
                    ticket,
                    answer,
                } => {
                    let last = answer != PlaceAnswer::Starting;
                    if !handle.awaited(player, ticket, last) {
                        continue;
                    }
                    let outcome = match answer {
                        PlaceAnswer::Address(address) => send_to(player, &address, transfers),
                        PlaceAnswer::Starting => QueueOutcome::Starting,
                        PlaceAnswer::Full => QueueOutcome::Full,
                        // the server tells it in the player's language too (`network::party`)
                        PlaceAnswer::NotLeader(why) => {
                            self.party_refusals.push(player);
                            QueueOutcome::Failed(why)
                        }
                        PlaceAnswer::Failed(err) => {
                            warn!("The hub gave no place to the player {player}: {err}");
                            QueueOutcome::Failed(err)
                        }
                    };
                    NetworkCall::Queue(player, outcome)
                }
                AnswerKind::Profile { player, profile } => {
                    if !world_map.players.contains_key(&player) {
                        continue;
                    }
                    NetworkCall::Profile(player, profile.map(wit_profile))
                }
                AnswerKind::Games(games) => {
                    NetworkCall::Games(games.map(|games| games.into_iter().map(wit_game).collect()))
                }
                AnswerKind::Report(credited) => NetworkCall::Report(credited.map(|credited| {
                    for credit in &credited {
                        let player = world_map
                            .accounts
                            .iter()
                            .find(|(_, account)| **account == credit.account)
                            .map(|(player, _)| *player);
                        if let (Some(player), Some(progress)) = (player, &credit.progress) {
                            self.progress.insert(player, progress_view(progress));
                        }
                    }
                    credited
                        .into_iter()
                        .map(|credit| WitCredit {
                            account: credit.account.hyphenated().to_string(),
                            coins: credit.coins,
                        })
                        .collect()
                })),
                AnswerKind::GhostSaved {
                    course,
                    account,
                    saved,
                } => NetworkCall::GhostSaved(
                    course,
                    account.hyphenated().to_string(),
                    saved.map(|saved| WitSavedGhost {
                        best: saved.best,
                        course_record: saved.record,
                    }),
                ),
                AnswerKind::GhostLoaded { request, run } => NetworkCall::GhostLoaded(
                    request,
                    run.and_then(|run| hold_ghost(world_map, run)),
                ),
            };
            let Some(pack) = self
                .packs
                .iter_mut()
                .find(|pack| pack.name == answer.pack && pack.network && !pack.disabled)
            else {
                continue;
            };
            pack.call(world_map, "network", |gameplay, store| match &call {
                NetworkCall::Queue(player, outcome) => {
                    gameplay.call_queue_result(store, *player, outcome)
                }
                NetworkCall::Profile(player, profile) => gameplay.call_profile_result(
                    store,
                    *player,
                    profile.as_ref().map_err(String::as_str),
                ),
                NetworkCall::Games(games) => {
                    gameplay.call_games_result(store, games.as_deref().map_err(String::as_str))
                }
                NetworkCall::Report(credited) => {
                    gameplay.call_report_result(store, credited.as_deref().map_err(String::as_str))
                }
                NetworkCall::GhostSaved(course, account, saved) => gameplay.call_ghost_saved(
                    store,
                    course,
                    account,
                    saved.as_ref().copied().map_err(String::as_str),
                ),
                NetworkCall::GhostLoaded(request, ghost) => gameplay.call_ghost_loaded(
                    store,
                    *request,
                    ghost.as_ref().map(Option::as_ref).map_err(String::as_str),
                ),
            });
        }
    }

    /// Closes the budget of the tick of every pack: the server's, after the calls of each tick,
    /// or a test's.
    pub fn end_tick(&mut self) {
        let now = Instant::now();
        for pack in &mut self.packs {
            pack.end_tick(now);
        }
    }
}

/// The player who killed `player`, dead, if one did: the shooter of the arrow that killed it,
/// or the striker of the blow.
fn killer_of(player: &Player) -> Option<PlayerId> {
    match player.death_cause {
        Some(DeathCause::Shot(killer) | DeathCause::Slain(killer)) if killer != player.id => {
            Some(killer)
        }
        _ => None,
    }
}

/// The id of the mob `id` in the contract.
fn wit_mob_id(id: shared::world::MobId) -> wit::MobId {
    wit::MobId {
        hi: (id >> 64) as u64,
        lo: id as u64,
    }
}

/// What `intent` tells the mob at `from` to do; `None` for `keep`. A point that is not finite,
/// which would make the mob's position a NaN, tells it to stand; one farther than
/// `INTENT_REACH` on an axis is brought back to it, so that the path search's sums stay small.
fn mob_intent(intent: Intent, from: Vec3) -> Option<MobIntent> {
    let reach = Vec3::splat(INTENT_REACH);
    let point = |at: wit::Vec3| {
        Some(Vec3::new(at.x, at.y, at.z))
            .filter(|at| at.is_finite() && from.is_finite())
            .map(|at| at.clamp(from - reach, from + reach))
    };
    Some(match intent {
        Intent::Keep => return None,
        Intent::Stand => MobIntent::Stand,
        Intent::Wander => MobIntent::Wander,
        Intent::WalkTo(at) => point(at).map_or(MobIntent::Stand, MobIntent::WalkTo),
        Intent::FlyTo(at) => point(at).map_or(MobIntent::Stand, MobIntent::FlyTo),
        Intent::Attack(player) => MobIntent::Attack(player),
    })
}

fn block_pos(pos: IVec3) -> BlockPos {
    BlockPos {
        x: pos.x,
        y: pos.y,
        z: pos.z,
    }
}

/// A call of an export of `network`, made of an answer of the hub.
enum NetworkCall {
    Queue(PlayerId, QueueOutcome),
    Profile(PlayerId, Result<WitProfile, String>),
    Games(Result<Vec<WitGameInfo>, String>),
    Report(Result<Vec<WitCredit>, String>),
    GhostSaved(String, String, Result<WitSavedGhost, String>),
    GhostLoaded(u64, Result<Option<WitLoadedGhost>, String>),
}

/// Holds the ghost of `run`, a run the hub gave, under the name of its account now: what the
/// mod is told of it, none for no run, or why its bytes could not be read.
fn hold_ghost(
    world_map: &mut ServerWorldMap,
    run: Option<rustcraft_protocol::api::GhostRun>,
) -> Result<Option<WitLoadedGhost>, String> {
    let Some(run) = run else {
        return Ok(None);
    };
    let bytes =
        rustcraft_protocol::api::ghost_bytes(&run.data).ok_or("the hub's ghost is not readable")?;
    let mut ghost = crate::ghosts::decode(&bytes)?;
    ghost.name.clone_from(&run.name);
    Ok(Some(WitLoadedGhost {
        ghost: world_map.ghosts.hold(ghost),
        account: run.account.hyphenated().to_string(),
        name: run.name,
        time_ms: run.time_ms,
    }))
}

/// Sends `player` to the place `address` the hub gave it, with its connect token: how it went.
fn send_to(
    player: PlayerId,
    address: &RealmAddress,
    transfers: &mut PendingTransfers,
) -> QueueOutcome {
    let token = match address.connect_token.as_deref().map(decode_token) {
        None => None,
        Some(Some(token)) => Some(token),
        Some(None) => {
            return QueueOutcome::Failed("the hub's connect token is not readable".to_string())
        }
    };
    let host = if address.host.contains(':') && !address.host.starts_with('[') {
        format!("[{}]", address.host)
    } else {
        address.host.clone()
    };
    match transfers.push(player, format!("{host}:{}", address.port), token) {
        Ok(()) => QueueOutcome::Sent,
        Err(TransferRefused::NoToken) => {
            QueueOutcome::Failed("the hub gave no connect token".to_string())
        }
    }
}

fn wit_profile(profile: NetworkProfile) -> WitProfile {
    WitProfile {
        coins: profile.coins,
        played: profile.played,
        wins: profile.wins,
        games: profile
            .games
            .into_iter()
            .map(|stats| WitGameStats {
                game: stats.game,
                played: stats.played,
                wins: stats.wins,
                best_score: stats.best_score,
                best_time_ms: stats.best_time_ms,
            })
            .collect(),
    }
}

fn wit_game(game: NetworkGameInfo) -> WitGameInfo {
    WitGameInfo {
        id: game.id,
        name: game.name,
        min_players: game.min_players,
        max_players: game.max_players,
        players: game.players,
        instances: game.instances,
        rounds_week: game.rounds_week,
    }
}

/// Hands the answers of the hub to the mods of a server of the official network
/// (`Mods::network_answers`), and sends the players placed. Runs at the end of
/// `ServerSet::Simulate`, before the transfers are sent.
pub fn network_system(
    mut mods: ResMut<Mods>,
    mut world_map: ResMut<ServerWorldMap>,
    mut transfers: ResMut<PendingTransfers>,
) {
    if mods.hub.is_some() {
        mods.network_answers(&mut world_map, &mut transfers);
    }
}

/// Hands the events of the tick to the mods (`Mods::events`): the joins, leaves, deaths and
/// respawns of the players and the blocks they broke and placed. Runs at the end of
/// `ServerSet::Simulate`, after every source of damage of the tick.
pub fn events_system(mut mods: ResMut<Mods>, mut world_map: ResMut<ServerWorldMap>) {
    mods.events(&mut world_map);
}

/// Hands the clicks of the tick on `Scripted` blocks to the mods, in the order they came, then
/// those with their items, then those on their mobs. Runs
/// right after `handle_player_inputs_system`, which queues them.
pub fn use_system(mut mods: ResMut<Mods>, mut world_map: ResMut<ServerWorldMap>) {
    let uses = std::mem::take(&mut world_map.mod_uses);
    for (player, used) in uses {
        mods.use_block(player, used, &mut world_map);
    }
    let uses = std::mem::take(&mut world_map.mod_item_uses);
    for (player, used) in uses {
        mods.use_item(player, used, &mut world_map);
    }
    let uses = std::mem::take(&mut world_map.mod_mob_uses);
    for (player, mob) in uses {
        mods.use_mob(player, mob, &mut world_map);
    }
}

/// Hands the mobs of the kinds of the packs to their mods every `THINK_INTERVAL` ticks
/// (`Mods::think`). Runs first in the chain of the mobs, before `mob_behavior_system` carries
/// out what they were told.
pub fn think_system(
    mut mods: ResMut<Mods>,
    mut world_map: ResMut<ServerWorldMap>,
    time: Res<ServerTime>,
) {
    shared::perf_scope!("server.mods.think");
    mods.think(time.0, &mut world_map);
}

/// Hands the random ticks of the tick that the mods registered to them, then calls the timers
/// due. Runs right after `world::ticks::block_ticks_system`, which queues the ticks. The ground
/// the mods read is the generator's once the server made it.
pub fn tick_system(
    mut mods: ResMut<Mods>,
    mut world_map: ResMut<ServerWorldMap>,
    time: Res<ServerTime>,
    generator: Option<Res<LoadedGenerator>>,
) {
    if let Some(LoadedGenerator(generator)) = generator.as_deref() {
        if !mods
            .generator
            .as_ref()
            .is_some_and(|known| Arc::ptr_eq(known, generator))
        {
            let seed = mods.seed;
            mods.set_terrain(seed, Some(generator));
        }
    }
    let cells = std::mem::take(&mut world_map.mod_ticks);
    if !cells.is_empty() {
        mods.random_ticks(&cells, &mut world_map);
    }
    mods.tick(time.0, &mut world_map);
}

/// The floor of a world whose engine's bottom is `bottom`, with the worldgen mods `worldgen`: the
/// lowest of their regions, never above the bottom (`ChunkMap::floor`).
pub fn floor_of(worldgen: &WorldgenMods, bottom: i32) -> i32 {
    worldgen.floor().map_or(bottom, |floor| floor.min(bottom))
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

/// How far back a replay may begin, in ticks of the world: a minute, as the clients keep
/// what they received (`client::replay`).
const REPLAY_REACH: u64 = 60 * shared::TICKS_PER_SECOND;

/// The views of the ceremony of a round each player was last sent: one the same is not sent
/// again, and none is sent to take away what was never shown.
#[derive(Default)]
struct Ceremonies {
    intros: HashMap<PlayerId, RoundIntroView>,
    huds: HashMap<PlayerId, RoundHudView>,
    results: HashMap<PlayerId, RoundResultsView>,
    /// The series of rounds (`set-round-series`).
    series: HashMap<PlayerId, RoundSeriesView>,
    /// The bars of the bosses (`set-boss-bar`).
    bosses: HashMap<PlayerId, ModBossBarView>,
    /// The players a player who watches may follow (`set-spectating`).
    spectating: HashMap<PlayerId, Vec<WatchedPlayerView>>,
    /// The shots of the camera (`set-camera-shot`).
    shots: HashMap<PlayerId, CameraShotView>,
    /// The shops of the mods, kept as if they did not open (`set-shop`).
    shops: HashMap<PlayerId, ShopView>,
    /// The replays (`set-replay`), their windows in ticks of the world as the mod gave them.
    replays: HashMap<PlayerId, ReplayView>,
    /// The real-time ticks each window of a replay was read as, at its first call: the votes
    /// that change send the same window again, read once.
    windows: HashMap<(u64, u64), (u64, u64)>,
}

impl Ceremonies {
    fn retain(&mut self, keep: impl Fn(&PlayerId) -> bool) {
        self.intros.retain(|player, _| keep(player));
        self.huds.retain(|player, _| keep(player));
        self.results.retain(|player, _| keep(player));
        self.series.retain(|player, _| keep(player));
        self.bosses.retain(|player, _| keep(player));
        self.spectating.retain(|player, _| keep(player));
        self.shots.retain(|player, _| keep(player));
        self.shops.retain(|player, _| keep(player));
        self.replays.retain(|player, _| keep(player));
    }
}

/// Whether `view` differs from what `player` was last sent of it in `sent`, which then holds it.
fn changed<T: Clone + PartialEq>(
    sent: &mut HashMap<PlayerId, T>,
    player: PlayerId,
    view: &Option<T>,
) -> bool {
    match view {
        None => sent.remove(&player).is_some(),
        Some(view) => sent.insert(player, view.clone()).as_ref() != Some(view),
    }
}

/// Sends what the mods asked of the network during the tick: chat lines and titles to their
/// player, sounds to the players within `SOUND_RADIUS` blocks; puts the rules they set in force
/// for the next tick (`Mods::sync_rules`); the commands of the mods to
/// everyone when a reload or a disabled pack changed them; and what is to be told of the mods:
/// to the operators once one is connected, for those of the start. Then closes the tick's
/// budget. Runs once, at the start of `ServerSet::Broadcast`, after every call of the tick.
pub fn flush_system(
    mut mods: ResMut<Mods>,
    mut server: ResMut<RenetServer>,
    lobby: Res<ServerLobby>,
    (permissions, config, (time, realtime), world_map, rules): (
        Res<Permissions>,
        Res<GameServerConfig>,
        (Res<ServerTime>, Option<Res<crate::init::RealtimeTick>>),
        Res<ServerWorldMap>,
        Option<ResMut<WorldRules>>,
    ),
    (mut conversation, mut rate): (
        Option<ResMut<ChatConversation>>,
        Option<ResMut<crate::network::broadcast_chat::ChatRate>>,
    ),
) {
    mods.end_tick();
    let realtime = realtime.map_or(
        crate::init::RealtimeTick(time.0 * shared::WORLD_TICK_RATIO),
        |r| *r,
    );
    // the rules the mods set, which the next tick follows
    match rules {
        Some(mut rules) => {
            let mut changed = *rules;
            mods.sync_rules(&mut changed);
            if changed != *rules {
                *rules = changed;
            }
        }
        None => mods.sync_rules(&mut WorldRules::default()),
    }
    // the calls of the next tick
    mods.set_now(time.0 + 1);
    let outbox: Vec<Outgoing> = mods.packs.iter_mut().flat_map(Pack::take_outbox).collect();
    for outgoing in outbox {
        match outgoing {
            Outgoing::Tell { player, text } => {
                if lobby.players.contains_key(&player) {
                    server.send_game_message(player, server_chat(text));
                }
            }
            Outgoing::Say { bot, text } => {
                // as a player's message (`handlers::chat_message`): the same rate, the same
                // history and the same line; a bot has no account, which no mute can name
                let Some(name) = world_map.players.get(&bot).map(|p| p.name.clone()) else {
                    continue;
                };
                let mut scratch = ChatConversation::default();
                let history = conversation.as_deref_mut().unwrap_or(&mut scratch);
                let Some(message) = crate::network::broadcast_chat::said(
                    history,
                    rate.as_deref_mut(),
                    &name,
                    text,
                    std::time::Instant::now(),
                ) else {
                    continue;
                };
                mods.heard(bot, &message.content);
                for &id in lobby.players.keys() {
                    server
                        .send_game_message(id, ServerToClientMessage::ChatMessage(message.clone()));
                }
            }
            Outgoing::Title {
                player,
                title,
                subtitle,
            } => {
                if lobby.players.contains_key(&player) {
                    server.send_game_message(
                        player,
                        ServerToClientMessage::ModTitle { title, subtitle },
                    );
                }
            }
            Outgoing::Sidebar {
                player,
                title,
                lines,
            } => {
                if !lobby.players.contains_key(&player) {
                    continue;
                }
                let changed = if lines.is_empty() {
                    mods.sidebars.remove(&player).is_some()
                } else {
                    let sidebar = (title.clone(), lines.clone());
                    mods.sidebars.insert(player, sidebar.clone()) != Some(sidebar)
                };
                if changed {
                    server.send_game_message(
                        player,
                        ServerToClientMessage::ModSidebar { title, lines },
                    );
                }
            }
            Outgoing::ActionBar { player, text } => {
                if lobby.players.contains_key(&player) {
                    server.send_game_message(player, ServerToClientMessage::ModActionBar { text });
                }
            }
            Outgoing::WaitingRoom { player, room } => {
                if !lobby.players.contains_key(&player) {
                    continue;
                }
                let changed = match &room {
                    None => mods.waiting_rooms.remove(&player).is_some(),
                    Some(room) => {
                        mods.waiting_rooms.insert(player, room.clone()).as_ref() != Some(room)
                    }
                };
                if changed {
                    server.send_game_message(player, ServerToClientMessage::WaitingRoom(room));
                }
            }
            Outgoing::SoundHere {
                player,
                name,
                volume,
                pitch,
            } => {
                let message = ServerToClientMessage::ModSoundHere {
                    name,
                    volume,
                    pitch,
                };
                send_to_player(&mut server, &lobby, player, message);
            }
            Outgoing::Look { player, yaw, pitch } => {
                let message = ServerToClientMessage::ModLook { yaw, pitch };
                send_to_player(&mut server, &lobby, player, message);
            }
            Outgoing::SelectSlot { player, slot } => {
                send_to_player(
                    &mut server,
                    &lobby,
                    player,
                    ServerToClientMessage::SelectSlot(slot),
                );
            }
            Outgoing::BuildZones { player, zones } => {
                let message = ServerToClientMessage::BuildZones(zones);
                send_to_player(&mut server, &lobby, player, message);
            }
            Outgoing::Cooldown {
                player,
                item,
                ticks,
            } => {
                let message = ServerToClientMessage::ItemCooldown { item, ticks };
                send_to_player(&mut server, &lobby, player, message);
            }
            Outgoing::LangTitle {
                player,
                title,
                subtitle,
            } => {
                let message = ServerToClientMessage::ModLangTitle { title, subtitle };
                send_to_player(&mut server, &lobby, player, message);
            }
            Outgoing::LangActionBar { player, text } => {
                let message = ServerToClientMessage::ModLangActionBar(text);
                send_to_player(&mut server, &lobby, player, message);
            }
            Outgoing::LangChat { player, text } => {
                let message = ServerToClientMessage::ModLangChat(text);
                send_to_player(&mut server, &lobby, player, message);
            }
            Outgoing::RoundIntro { player, view } => {
                if lobby.players.contains_key(&player)
                    && changed(&mut mods.ceremonies.intros, player, &view)
                {
                    server.send_game_message(player, ServerToClientMessage::RoundIntro(view));
                }
            }
            Outgoing::RoundHud { player, view } => {
                if lobby.players.contains_key(&player)
                    && changed(&mut mods.ceremonies.huds, player, &view)
                {
                    server.send_game_message(player, ServerToClientMessage::RoundHud(view));
                }
            }
            Outgoing::RoundResults { player, mut view } => {
                // the progression the hub counted shows on the results; it goes with them
                match &mut view {
                    Some(view) => view.progress = mods.progress.get(&player).cloned(),
                    None => {
                        mods.progress.remove(&player);
                    }
                }
                if lobby.players.contains_key(&player)
                    && changed(&mut mods.ceremonies.results, player, &view)
                {
                    server.send_game_message(player, ServerToClientMessage::RoundResults(view));
                }
            }
            Outgoing::RoundSeries { player, view } => {
                if lobby.players.contains_key(&player)
                    && changed(&mut mods.ceremonies.series, player, &view)
                {
                    server.send_game_message(player, ServerToClientMessage::RoundSeries(view));
                }
            }
            Outgoing::StartNight { player } => mods.night_asks.push(player),
            Outgoing::BossBar { player, view } => {
                if lobby.players.contains_key(&player)
                    && changed(&mut mods.ceremonies.bosses, player, &view)
                {
                    server.send_game_message(player, ServerToClientMessage::ModBossBar(view));
                }
            }
            Outgoing::OpenScreen { player, screen } => mods.screen_asks.push((player, screen)),
            Outgoing::SetHall(plinths) => mods.hall = Some(plinths),
            Outgoing::Scenery { pack, change } => mods.scenery.apply(&pack, change),
            Outgoing::Spectating { player, view } => {
                if lobby.players.contains_key(&player)
                    && changed(&mut mods.ceremonies.spectating, player, &view)
                {
                    server.send_game_message(player, ServerToClientMessage::Spectating(view));
                }
            }
            Outgoing::Replay { player, view } => {
                if lobby.players.contains_key(&player)
                    && changed(&mut mods.ceremonies.replays, player, &view)
                {
                    let view = view.map(|mut view| {
                        let windows = &mut mods.ceremonies.windows;
                        let (from, to) =
                            *windows.entry((view.from, view.to)).or_insert_with(|| {
                                let realtime = |at: u64| {
                                    let ago = time.0.saturating_sub(at).min(REPLAY_REACH);
                                    realtime.0.saturating_sub(ago * shared::WORLD_TICK_RATIO)
                                };
                                (realtime(view.from), realtime(view.to))
                            });
                        (view.from, view.to) = (from, to);
                        view
                    });
                    if mods.ceremonies.replays.is_empty() {
                        mods.ceremonies.windows.clear();
                    }
                    server.send_game_message(player, ServerToClientMessage::Replay(view));
                }
            }
            Outgoing::CameraShot { player, view } => {
                if lobby.players.contains_key(&player)
                    && changed(&mut mods.ceremonies.shots, player, &view)
                {
                    server.send_game_message(player, ServerToClientMessage::CameraShot(view));
                }
            }
            Outgoing::Shop { player, view } => {
                let opens = view.as_ref().is_some_and(|view| view.open);
                let kept = view.clone().map(|view| ShopView {
                    open: false,
                    ..view
                });
                if lobby.players.contains_key(&player)
                    && (changed(&mut mods.ceremonies.shops, player, &kept) || opens)
                {
                    server.send_game_message(player, ServerToClientMessage::Shop(view));
                }
            }
            Outgoing::Sound { name, at, volume } => {
                let message = ServerToClientMessage::ModSound { name, at, volume };
                for &id in lobby.players.keys() {
                    if world_map
                        .players
                        .get(&id)
                        .is_some_and(|player| player.position.distance(at) <= SOUND_RADIUS)
                    {
                        server.send_game_message(id, message.clone());
                    }
                }
            }
        }
    }
    // the panels of the players who left: sent again if they come back
    mods.sidebars
        .retain(|player, _| lobby.players.contains_key(player));
    mods.waiting_rooms
        .retain(|player, _| lobby.players.contains_key(player));
    mods.ceremonies
        .retain(|player| lobby.players.contains_key(player));
    mods.progress
        .retain(|player, _| lobby.players.contains_key(player));
    // the scenery of the packs that stopped, and the marks of the mobs gone, go
    let live: Vec<String> = mods
        .packs
        .iter()
        .filter(|pack| !pack.disabled)
        .map(|pack| pack.name.clone())
        .collect();
    let live: Vec<&str> = live.iter().map(String::as_str).collect();
    mods.scenery.settle();
    mods.scenery.keep_packs(&live);
    mods.scenery
        .forget_mobs(|mob| world_map.mobs.contains_key(&mob));
    let changes = mods.scenery.take_changes();
    if !changes.is_empty() {
        send_to_players(&mut server, &lobby, ServerToClientMessage::Scenery(changes));
    }
    let names = mods.names();
    if names != mods.told_names {
        send_to_players(
            &mut server,
            &lobby,
            ServerToClientMessage::ModCommands(names.clone()),
        );
        mods.told_names = names;
    }
    let told: Vec<PlayerId> = operators(&lobby, &permissions, |id| config.is_owner(id)).collect();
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

/// Sends `message` to `player`, if it is connected.
fn send_to_player(
    server: &mut RenetServer,
    lobby: &ServerLobby,
    player: PlayerId,
    message: ServerToClientMessage,
) {
    if lobby.players.contains_key(&player) {
        server.send_game_message(player, message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of packs under `root`, each with the sources of a mod and nothing built.
    fn unbuilt_packs(root: &Path, names: &[&str]) -> PathBuf {
        for name in names {
            let sources = root.join(name).join("mod");
            std::fs::create_dir_all(&sources).unwrap();
            std::fs::write(sources.join("Cargo.toml"), "").unwrap();
        }
        root.to_path_buf()
    }

    /// A pack the world has off runs no mod, neither now nor on a reload: its folder is not
    /// among the packs, which keep the base game's and the network packs'.
    #[test]
    fn a_pack_the_world_has_off_runs_no_mod() {
        let tmp = tempfile::tempdir().unwrap();
        let content = unbuilt_packs(&tmp.path().join("content"), &["abyss", "extra"]);
        std::fs::create_dir_all(content.join("rustcraft")).unwrap();
        // a pack whose folder is not its id is named by its id
        std::fs::write(
            content
                .join("extra")
                .join(shared::content::manifest::PACK_FILE),
            r#"id = "extra_pack"
version = "1.0.0"
name = { en = "Extra" }"#,
        )
        .unwrap();
        let network = unbuilt_packs(&tmp.path().join("network"), &["lobby"]);
        let lobby = vec![("lobby".to_string(), network.join("lobby"))];
        let names = |mods: &Mods| {
            mods.folders()
                .into_iter()
                .map(|(name, _)| name)
                .collect::<Vec<_>>()
        };

        let mut mods = Mods::start_selected_on_network(
            Some(&content),
            Some(Vec::new()),
            &lobby,
            None,
            ModLimits::default(),
            0,
            &WorldGenSettings::default(),
        )
        .unwrap();
        assert_eq!(names(&mods), ["lobby", "rustcraft"]);
        let told: Vec<String> = mods.take_notices().into_iter().map(|n| n.text).collect();
        assert_eq!(told, ["Mod lobby is not built: run just build-mods lobby"]);
        assert_eq!(mods.enabled_packs(), Some(&[][..]));

        let mods = Mods::start_selected_on_network(
            Some(&content),
            Some(vec!["abyss".to_string(), "extra_pack".to_string()]),
            &[],
            None,
            ModLimits::default(),
            0,
            &WorldGenSettings::default(),
        )
        .unwrap();
        assert_eq!(names(&mods), ["abyss", "extra", "rustcraft"]);

        // no selection: every pack, as before the manifests
        let mods = Mods::start(Some(&content), ModLimits::default());
        assert_eq!(names(&mods), ["abyss", "extra", "rustcraft"]);
        assert_eq!(mods.enabled_packs(), None);
    }

    #[test]
    fn the_network_packs_are_among_the_packs_only_when_asked_for() {
        let tmp = tempfile::tempdir().unwrap();
        let content = unbuilt_packs(&tmp.path().join("content"), &["abyss"]);
        // the base game's, which has no mod
        std::fs::create_dir_all(content.join("rustcraft")).unwrap();
        let network = unbuilt_packs(&tmp.path().join("network"), &["lobby", "floor"]);
        let limits = ModLimits::default;
        let settings = WorldGenSettings::default();

        let mut mods = Mods::start(Some(&content), limits());
        assert_eq!(
            mods.folders()
                .into_iter()
                .map(|(name, _)| name)
                .collect::<Vec<_>>(),
            ["abyss", "rustcraft"]
        );
        let told: Vec<String> = mods.take_notices().into_iter().map(|n| n.text).collect();
        assert_eq!(told, ["Mod abyss is not built: run just build-mods abyss"]);

        let lobby = vec![("lobby".to_string(), network.join("lobby"))];
        let mut mods =
            Mods::start_with_network(Some(&content), &lobby, limits(), 0, &settings).unwrap();
        assert_eq!(
            mods.folders(),
            [
                ("abyss".to_string(), content.join("abyss")),
                ("lobby".to_string(), network.join("lobby")),
                ("rustcraft".to_string(), content.join("rustcraft")),
            ]
        );
        let told: Vec<String> = mods.take_notices().into_iter().map(|n| n.text).collect();
        assert_eq!(
            told,
            [
                "Mod abyss is not built: run just build-mods abyss",
                "Mod lobby is not built: run just build-mods lobby"
            ]
        );

        // a network pack never takes the place of a pack of the content
        let clash = vec![("abyss".to_string(), network.join("lobby"))];
        let error = Mods::start_with_network(Some(&content), &clash, limits(), 0, &settings)
            .err()
            .unwrap();
        assert_eq!(
            error,
            "The network pack abyss has the name of a pack of the content"
        );
    }

    #[test]
    fn a_server_of_the_network_loads_the_worldgen_of_its_packs_only() {
        let tmp = tempfile::tempdir().unwrap();
        let content = tmp.path().join("content");
        let network = tmp.path().join("network");
        for pack in [content.join("abyss"), network.join("lobby")] {
            std::fs::create_dir_all(&pack).unwrap();
            std::fs::write(pack.join("worldgen.wasm"), "").unwrap();
        }
        let settings = WorldGenSettings::default();
        let names = |mods: &Mods| {
            mods.worldgen_files()
                .into_iter()
                .map(|(name, _)| name)
                .collect::<Vec<_>>()
        };

        let solo = Mods::start(Some(&content), ModLimits::default());
        assert_eq!(names(&solo), ["abyss"]);
        let lobby = vec![("lobby".to_string(), network.join("lobby"))];
        let on_network =
            Mods::start_with_network(Some(&content), &lobby, ModLimits::default(), 0, &settings)
                .unwrap();
        assert_eq!(names(&on_network), ["lobby"]);
    }

    #[test]
    fn a_point_of_a_mod_that_is_not_finite_makes_the_mob_stand() {
        let at = |x: f32| wit::Vec3 { x, y: 2.0, z: 3.0 };
        assert_eq!(
            mob_intent(Intent::FlyTo(at(1.0)), Vec3::ZERO),
            Some(MobIntent::FlyTo(Vec3::new(1.0, 2.0, 3.0)))
        );
        for x in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let fly = mob_intent(Intent::FlyTo(at(x)), Vec3::ZERO);
            assert_eq!(fly, Some(MobIntent::Stand));
            let walk = mob_intent(Intent::WalkTo(at(x)), Vec3::ZERO);
            assert_eq!(walk, Some(MobIntent::Stand));
        }
        let lost = Vec3::splat(f32::NAN);
        assert_eq!(
            mob_intent(Intent::WalkTo(at(1.0)), lost),
            Some(MobIntent::Stand)
        );
        assert_eq!(mob_intent(Intent::Keep, Vec3::ZERO), None);
    }

    #[test]
    fn a_point_of_a_mod_far_from_its_mob_is_brought_back_within_reach() {
        let from = Vec3::new(10.0, 64.0, -10.0);
        for far in [-3e9, 3e9, i32::MIN as f32, i32::MAX as f32] {
            let at = wit::Vec3 {
                x: far,
                y: far,
                z: 5.0,
            };
            let reach = INTENT_REACH;
            let expected = Vec3::new(10.0 + reach.copysign(far), 64.0 + reach.copysign(far), 5.0);
            assert_eq!(
                mob_intent(Intent::WalkTo(at), from),
                Some(MobIntent::WalkTo(expected))
            );
        }
    }

    /// What the reach guards: the path search's estimate of a goal near `i32::MIN` overflowed.
    #[test]
    fn a_mob_told_to_walk_to_the_edge_of_the_numbers_walks_without_overflow() {
        let from = Vec3::new(0.5, 0.0, 0.5);
        let at = wit::Vec3 {
            x: i32::MIN as f32,
            y: 0.0,
            z: i32::MIN as f32,
        };
        let Some(MobIntent::WalkTo(goal)) = mob_intent(Intent::WalkTo(at), from) else {
            panic!("a walk");
        };
        use crate::mob::path::{find_path, Cell, Walker};
        let walker = Walker {
            clearance: 2,
            max_drop: 3,
            opens_doors: false,
        };
        let start = from.floor().as_ivec3();
        let (found, _) = find_path(start, goal.floor().as_ivec3(), walker, 64, |_| Cell::Solid);
        assert_eq!(found, None, "walled in");
    }

    #[test]
    fn the_answer_of_a_mod_command_is_cut() {
        let wasm = testing::fixture("probe", "gameplay.wasm");
        let mut mods = Mods::start(None, ModLimits::default());
        mods.load_pack("probe", wasm.parent().unwrap()).unwrap();
        let mut world_map = ServerWorldMap::default();
        let player =
            shared::players::Player::new(1, "steve".into(), Vec3::ZERO, Default::default());
        world_map.players.insert(1, player);

        let answer = mods.run_command("probe flood 1", 1, &mut world_map);

        assert_eq!(answer, Some("y".repeat(TEXT_BYTES)));
    }
}
