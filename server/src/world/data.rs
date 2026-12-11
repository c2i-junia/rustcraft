use bevy::platform::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy::math::{IVec3, Vec3};
use bevy_ecs::resource::Resource;
use uuid::Uuid;

use super::block_numbers::SavedNumbers;
use super::cartography::PaperMaps;
use super::dropped_items::DroppedItems;
use super::home::{HomeEvents, Places};
use crate::mob::boss::Boss;
use crate::mob::combat::{BlowWaits, Recharges};
use crate::mob::villager::Trades;
use shared::{
    messages::PlayerId,
    players::game_mode::GameMode,
    players::{
        blocks::{PortalShot, UsedBlock, UsedItem},
        Player,
    },
    world::{
        hostiles::Difficulty, BlockId, ChunkMap, ChunkReach, DroppedItemId, ItemId, MobId,
        ServerMob,
    },
    GameFolderPaths, MIN_RENDER_DISTANCE,
};

pub const SAVE_PATH: &str = "saves/";

/// Everything the server knows about the world it runs.
#[derive(Resource, Default)]
pub struct ServerWorldMap {
    pub name: String,
    pub chunks: ChunkMap,
    /// For each connected client, what it has received of the world.
    pub sent_chunks: HashMap<PlayerId, SentChunks>,
    pub render_distances: RenderDistances,
    /// Where each player travels, which orders the chunks it is loaded and sent first.
    pub headings: super::heading::Headings,
    pub players: HashMap<PlayerId, Player>,
    pub mobs: HashMap<MobId, ServerMob>,
    /// The mobs of kinds no loaded pack defines, parked as the world saved them until their
    /// pack is back (`WorldMeta::orphaned_mobs`): each save writes them again untouched.
    pub orphaned_mobs: Vec<shared::world::meta::OrphanedMob>,
    /// The names of the pack kinds of mobs the world lists (`WorldMeta::mob_names`), those of
    /// packs that are not loaded included: each save lists them all again
    /// (`block_numbers::saved_mob_names`).
    pub saved_mob_names: Vec<String>,
    /// The mobs awake in this tick, the others sleeping far from every player (`mob::sleep`).
    pub awake_mobs: crate::mob::sleep::AwakeMobs,
    /// The chunks generated whose animals are not born yet, until a player comes near
    /// (`mob::birth`). Saved in `world.ron`.
    pub unborn: crate::mob::birth::Unborn,
    /// The mobs that appeared, moved or changed what they do since the last broadcast.
    pub changed_mobs: HashSet<MobId>,
    /// The mobs killed since the last broadcast, taken out of the world: the clients are told
    /// they died (`MobSlain`), and draw them falling, rather than only that they are gone.
    pub slain_mobs: HashSet<MobId>,
    /// The projectiles that moved in this real-time tick (`MobKind::is_projectile`): their motions
    /// go to the clients at every real-time tick, the other mobs' at the world rate
    /// (`broadcast_world::broadcast_projectiles_system`).
    pub moved_projectiles: HashSet<MobId>,
    /// Where the projectiles that landed since the last broadcast ended: the real-time tick and
    /// their centre there (`MobEnd`), told with their removal (`MobRemoved`), so that the clients
    /// draw them on to what they hit.
    pub mob_ends: HashMap<MobId, shared::messages::mob::MobEnd>,
    /// Where the fireballs the mods launched burst, kept a second for their mods to read
    /// (`mobs.fireball`).
    pub fireball_bursts: HashMap<MobId, crate::mob::fireball::Burst>,
    /// For each connected client, the mobs it has been sent and holds, with the look it was last
    /// sent of each and whether it owes its motion (`broadcast_world::SentMob`).
    pub sent_mobs: HashMap<PlayerId, HashMap<MobId, crate::world::broadcast_world::SentMob>>,
    /// What each client was last sent of the players (`player_states`).
    pub sent_players: HashMap<PlayerId, crate::world::player_states::SentPlayers>,
    pub dropped_items: DroppedItems,
    /// The primed TNT, the blasts of the tick and the shields against them (`explosion`).
    pub tnt: crate::world::explosion::Tnts,
    /// The quakes of the giants to send and the cells they crush (`mob::giants`).
    pub giants: crate::mob::giants::GiantWorld,
    /// For each connected client, the dropped items it has been told of.
    pub sent_items: HashMap<PlayerId, HashSet<DroppedItemId>>,
    /// The chunks that are new or changed since they were last handed to the writer.
    pub dirty_chunks: HashSet<IVec3>,
    /// The chunks loaded that may hold a pressure plate: the signal looks for what stands on
    /// the plates only while there are some (`signal::signal_system`). Those of the plates set
    /// after the signal's turn in a tick are added by the broadcast, which takes their changes.
    pub plate_chunks: HashSet<IVec3>,
    /// The players whose files the next save hands to the writer, as they were when queued, each
    /// with the name of its file without `.ron` (`player_file_stem`).
    pub players_to_save: Vec<(String, Player)>,
    /// The account of each connected player of a server in hub mode, which names its file.
    pub accounts: HashMap<PlayerId, Uuid>,
    /// The group of each account connected in one, on a server of the official network, as a
    /// key the same for all its members (`network::party`), which the mods read
    /// (`players.party`): their games put a group in one team.
    pub parties: HashMap<Uuid, Uuid>,
    /// The folder of the world, whose files hold the saved chunks not loaded yet: a chunk is
    /// read from there when a player first needs it. `None` generates every chunk.
    pub saved: Option<PathBuf>,
    /// The numbers the world saves its blocks and its items as, shared with the writer.
    pub numbers: Arc<SavedNumbers>,
    /// Where a new player appears, and a dead one comes back (`generation::spawn_position`).
    pub spawn: Vec3,
    pub places: Places,
    pub home: HomeEvents,
    /// The recharge of the blows of each player (`mob::combat::interact`).
    pub recharges: Recharges,
    /// Time left before each player feeds an animal again (`mob::combat::interact`).
    pub feed_waits: BlowWaits,
    /// The trades of the players with the villagers.
    pub trades: Trades,
    /// The shots of the portal gun of this tick, by shooter, until they are sent.
    pub portal_shots: Vec<(PlayerId, PortalShot)>,
    /// How hard the world is: whether hostile mobs live in it. Saved in `world.ron`.
    pub difficulty: Difficulty,
    /// The game mode a new player starts in, chosen with the world. Saved in `world.ron`.
    pub game_mode: GameMode,
    /// The Ember Mother and her fight.
    pub boss: Boss,
    /// The guardians of the structures, and those beaten (`mob::guardians`).
    pub guardians: crate::mob::guardians::Guardians,
    /// The paper maps, and what the players were sent of them and of their waypoints.
    pub paper_maps: PaperMaps,
    /// The prints of the cameras, the photo frames they hang on, and what the players were
    /// sent of them.
    pub photos: crate::photos::Photos,
    /// The floats of the fishing rods cast.
    pub fishing: crate::mob::fishing::Lines,
    /// The ghosts of the races the mods record and play (`ghosts`).
    pub ghosts: crate::ghosts::Ghosts,
    /// The saved maps the mods placed, laid into their chunks as they load (`saved_map`).
    pub placed_maps: crate::world::saved_map::PlacedMaps,
    /// The clicks of this tick on `Scripted` blocks, by player, until the mods get them
    /// (`mods::use_system`).
    pub mod_uses: Vec<(PlayerId, UsedBlock)>,
    /// The right clicks of this tick with the items of the mods, by player, until the mods get
    /// them (`mods::use_system`).
    pub mod_item_uses: Vec<(PlayerId, UsedItem)>,
    /// The right clicks of this tick on the mobs of the kinds of the mods
    /// (`ModEvents::mobs`), by player, until the mods get them (`mods::use_system`).
    pub mod_mob_uses: Vec<(PlayerId, MobId)>,
    /// The tick each item of each player recharges until (`players.set-cooldown`): its clicks
    /// reach no mod until then. Not saved.
    pub mod_cooldowns: HashMap<(PlayerId, ItemId), u64>,
    /// The cells of this tick's random ticks whose block a mod registered, with that block,
    /// until the mods get them (`mods::tick_system`).
    pub mod_ticks: Vec<(IVec3, BlockId)>,
    /// The joins, leaves, deaths and respawns of the players, and the blocks they broke and
    /// placed, until the mods get them (`mods::events_system`).
    pub mod_events: crate::mods::ModEvents,
    /// The players the movers squeezed lately, until the mods read them (`movers.squeezed`).
    /// Not saved.
    pub squeezes: Vec<super::movers::Squeeze>,
    /// The server's real-time tick, which the mods key the paths of their movers in.
    pub realtime: u64,
    /// The number of the last mover a mod spawned.
    pub next_mover: shared::world::MoverId,
    /// Where the mods asked each player to respawn, its feet there (`players.set-spawn`), in
    /// place of its bedroll and of `spawn`. Not saved.
    pub mod_spawns: HashMap<PlayerId, Vec3>,
    /// Who may hurt whom among the players: `WorldRules::pvp`, kept here by
    /// `world::rules::apply_rules_system`, and the teams of the mods (`players.set-team`).
    pub duels: crate::mob::combat::Duels,
    /// The contents of each player's ender chest (`world::private_chests`). Not saved.
    pub ender_chests: HashMap<PlayerId, shared::world::Container>,
    /// The chests the mods keep for a team (`world.set-chest-team`), by their cells. Not saved.
    pub chest_teams: HashMap<IVec3, String>,
    /// The boxes of the players and of the mobs over the last ticks, which a blow, an arrow or
    /// a fireball is judged against where its striker saw them (`mob::rewind`). Not saved.
    pub history: crate::mob::rewind::WorldHistory,
    /// The blows of the players on each other of the tick, until they are sent to the players
    /// near (`combat::send_strikes_system`).
    pub player_strikes: Vec<shared::messages::PlayerStruck>,
    /// What the training dummies told the players who struck them or met their blows this tick
    /// (`mob::dummy`), sent over their hotbars with the blows (`send_strikes_system`).
    pub training_reports: Vec<(shared::messages::PlayerId, shared::messages::LangText)>,
    /// The bots of the mods: players with no connection, moved as their mod orders (`bots`).
    /// Not saved.
    pub bots: crate::bots::Bots,
    /// The spells cast and what they raised (`spells`).
    pub spells: crate::spells::Spells,
    /// The natural disasters running and settling (`world::disasters`).
    pub disasters: crate::world::disasters::Disasters,
    /// The operators' edits of the world: received, under way, and what each may undo
    /// (`world_edit`). Not saved.
    pub world_edit: crate::world_edit::WorldEdits,
    /// The `/agent on` and `/agent off` of the tick, by author, answered on the next world tick
    /// (`agent::agent_switch_system`). Not saved.
    pub agent_switches: Vec<(PlayerId, bool)>,
    /// The messages of `/claude` of the tick, by author, taken on the next world tick
    /// (`agent::claude_system`). Not saved.
    pub claude_messages: Vec<(PlayerId, String)>,
    /// Whether nothing of the world is written (`init::ServerOptions::ephemeral`): a player who
    /// joins is a new one, whatever was saved of it.
    pub ephemeral: bool,
    /// The render distance around `spawn` whose chunks the server makes as it starts and keeps
    /// loaded with no player near (`spawn_reach`); 0 for none.
    pub kept_at_spawn: i32,
    /// The tick the time of day stands still at, while `WorldRules::daylight_cycle` is off
    /// (`world::rules`); the clock of the server goes on (`ServerTime`).
    pub day_frozen_at: Option<u64>,
    /// The time of day a mod asked for (`world.set-time-of-day`), in ticks from the start of a
    /// day, until `world::rules::daylight_system` sets it.
    pub day_time_asked: Option<u64>,
    /// What the world was made with (`WorldMeta::manifest`), saved again as it was loaded.
    pub manifest: Option<shared::WorldManifest>,
}

/// The most render distance around the spawn of an ephemeral world kept loaded
/// (`ServerWorldMap::kept_at_spawn`): the network's lobbies and games give 8.
pub const MOST_KEPT_AT_SPAWN: u32 = 12;

impl ServerWorldMap {
    /// The chunks around the spawn the server keeps loaded with no player near
    /// (`kept_at_spawn`): those of an ephemeral world, the network's lobbies and games, made
    /// again at each visit otherwise. A player who joined the lobby when no one was in it waited
    /// for its chunks to be generated, about 200 a second, and its join generated those next to
    /// it on the tick (300 ms).
    pub fn spawn_reach(&self) -> Option<ChunkReach> {
        (self.kept_at_spawn > 0).then(|| {
            ChunkReach::new(
                shared::world::world_position_to_chunk_position(self.spawn),
                self.kept_at_spawn,
                self.chunks.portals(),
            )
        })
    }

    /// The tick whose time of day the world is at, the server's clock being at `now`: `now`,
    /// unless the day stands still.
    pub fn day_tick(&self, now: u64) -> u64 {
        self.day_frozen_at.unwrap_or(now)
    }
}

/// What one client has received of the world.
#[derive(Default, Debug)]
pub struct SentChunks {
    /// The chunks it has received.
    pub chunks: HashSet<IVec3>,
    /// The reach of its player (its chunk, its render distance, its heading and the portals),
    /// with how many of the chunks within its render distance, in the order they are sent
    /// (`ChunkReach::offsets`), it holds all of: until the reach changes, those are not looked
    /// at again. A client is sent every chunk within reach that the server holds, so it lacks
    /// nothing once that is all of them. With the offsets of the reach (`ChunkReach::offsets`),
    /// kept with it: near the sky wells, those of more players than are kept for all
    /// (`well_offsets`) would otherwise be merged again on every tick.
    pub progress: Option<(ChunkReach, usize, Arc<[IVec3]>)>,
    /// The chunks around the twins of the portals it sees that it is sent
    /// (`ChunkReach::portal_chunks`), worked out once per reach, with how many of them, in order,
    /// it holds all of: the render distance of an approached twin is thousands of chunks, not to
    /// be listed and looked at again on every tick.
    pub portal_progress: Option<(ChunkReach, Arc<[IVec3]>, usize)>,
    /// The chunks its client keeps of this world, which it is not sent whole while unchanged.
    pub kept: KeptChunks,
    /// The generation of the copy of each chunk of `chunks` it was sent
    /// (`WorldUpdate::generation`): the number of the broadcast that sent it (`broadcasts`), 0
    /// for one it keeps unchanged. The updates of the blocks of a chunk name it
    /// (`BlockUpdate::generation`), for the client to apply them on that copy.
    pub generations: HashMap<IVec3, u64>,
    /// How many broadcasts looked at it: the generation of the chunks the last one sent.
    pub broadcasts: u64,
    /// How many chunks it is sent, as its link allows.
    pub pace: crate::world::broadcast_world::ChunkPace,
}

/// How long a client that keeps chunks (`AuthRegisterRequest::chunk_cache`) is waited for to
/// say which (`CachedChunks`) before its chunks are sent all the same: about a round trip is
/// enough.
pub const KEPT_CHUNKS_WAIT: Duration = Duration::from_secs(1);

/// The chunks a client keeps of the world (`ClientToServerMessage::CachedChunks`).
#[derive(Default, Debug)]
pub struct KeptChunks {
    /// Those it holds and has not been sent yet, with the hash of their cells
    /// (`Chunk::content_hash`).
    pub held: HashMap<IVec3, u64>,
    /// Until when no chunk is sent to it, while it has not said which it holds.
    pub waiting_until: Option<Instant>,
    /// Those the last broadcast found unchanged: sent as their positions
    /// (`ChunksUnchanged`).
    pub unchanged: Vec<IVec3>,
}

impl KeptChunks {
    /// Whether no chunk may be sent yet, at `now`: forgets the wait once it is over.
    pub fn waits(&mut self, now: Instant) -> bool {
        match self.waiting_until {
            Some(until) if now < until => true,
            Some(_) => {
                self.waiting_until = None;
                false
            }
            None => false,
        }
    }
}

/// The render distance of each authenticated player, in chunks, as the server grants it.
#[derive(Default, Debug)]
pub struct RenderDistances(HashMap<PlayerId, i32>);

impl RenderDistances {
    /// The render distance of `player`: `MIN_RENDER_DISTANCE` until it asked for one.
    pub fn get(&self, player: PlayerId) -> i32 {
        self.0
            .get(&player)
            .copied()
            .unwrap_or(MIN_RENDER_DISTANCE as i32)
    }

    /// Grants `player` the distance it asked for, kept between `MIN_RENDER_DISTANCE` and `max`.
    pub fn set(&mut self, player: PlayerId, asked: u32, max: u32) {
        let granted = asked.min(max).max(MIN_RENDER_DISTANCE);
        self.0.insert(player, granted as i32);
    }

    pub fn remove(&mut self, player: PlayerId) {
        self.0.remove(&player);
    }
}

/// The folder of the world `world_name`. The name must be a single plain path component, so
/// that no path is ever built from a name that could point outside the saves folder.
pub fn world_dir(game_folder_paths: &GameFolderPaths, world_name: &str) -> Result<PathBuf, String> {
    let mut components = Path::new(world_name).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(component)), None) if component == world_name => {}
        _ => return Err(format!("invalid world name {world_name:?}")),
    }
    Ok(game_folder_paths
        .game_folder_path
        .join(SAVE_PATH)
        .join(world_name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_render_distance_is_kept_within_the_bounds_and_defaults_to_the_least() {
        let mut distances = RenderDistances::default();
        assert_eq!(distances.get(1), MIN_RENDER_DISTANCE as i32);

        distances.set(1, 4, 6);
        distances.set(2, 40, 6);
        distances.set(3, 0, 6);
        assert_eq!(distances.get(1), 4);
        assert_eq!(distances.get(2), 6);
        assert_eq!(distances.get(3), MIN_RENDER_DISTANCE as i32);
        // a server whose maximum is below the least still grants the least
        distances.set(4, 3, 0);
        assert_eq!(distances.get(4), MIN_RENDER_DISTANCE as i32);

        distances.remove(1);
        assert_eq!(distances.get(1), MIN_RENDER_DISTANCE as i32);
    }

    #[test]
    fn world_names_that_are_not_a_single_component_are_refused() {
        let paths = GameFolderPaths {
            game_folder_path: "game".into(),
            assets_folder_path: "assets".into(),
        };
        assert_eq!(
            world_dir(&paths, "my world").unwrap(),
            Path::new("game/saves/my world")
        );
        for name in ["", ".", "..", "../x", "a/b", "/abs", "a/", "a/.."] {
            assert!(world_dir(&paths, name).is_err(), "{name:?}");
        }
    }
}
