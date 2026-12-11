//! What the client and the server have in common: the messages and their encoding, the
//! world containers, and the player simulation both sides run.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use bevy_ecs::resource::Resource;

pub mod channels;
pub mod claude;
pub mod codec;
pub mod commands;
pub mod content;
pub mod features;
pub mod messages;
pub mod players;
pub mod vehicles;
pub mod world;

pub use channels::*;
pub use codec::*;
pub use constants::*;
pub use features::{ActiveFeatures, WorldManifest};
pub use park::ServerPark;
pub use paths::*;
// the base under this crate, by the paths the rest of the game names it
pub use rc_core::{constants, gravity, markup, park, paths, perf, perf_scope, utils, web_files};
pub use rustcraft_protocol::status;

use players::game_mode::GameMode;
use world::hostiles::Difficulty;
use world::WorldGenSettings;

/// The saves of a world its embedded server finished writing, and the ones it failed to write
/// in full, for the client of the same process.
#[derive(Clone, Default, Debug)]
pub struct SaveCounter {
    saved: Arc<AtomicU64>,
    failed: Arc<AtomicU64>,
}

impl SaveCounter {
    /// The saves written in full.
    pub fn get(&self) -> u64 {
        self.saved.load(Ordering::Acquire)
    }

    pub fn bump(&self) {
        self.saved.fetch_add(1, Ordering::Release);
    }

    /// The saves of which something could not be written.
    pub fn failures(&self) -> u64 {
        self.failed.load(Ordering::Acquire)
    }

    pub fn bump_failure(&self) {
        self.failed.fetch_add(1, Ordering::Release);
    }
}

/// The render distance a friend gets in a solo world opened to friends, in chunks: what crosses
/// the hub's relay stays within its rate (`rustcraft_protocol::relay`). The host keeps its own.
pub const FRIEND_RENDER_DISTANCE: u32 = 12;

/// The player of a solo world, and whether the world is open to friends through the hub's
/// relay. The client that runs the integrated server keeps a clone and opens or closes it; the
/// server reads it, so nothing goes over the network.
#[derive(Clone, Debug)]
pub struct SoloHost {
    /// The client id of the player whose world it is.
    pub host: u64,
    open: Arc<AtomicBool>,
}

impl SoloHost {
    pub fn new(host: u64) -> Self {
        Self {
            host,
            open: Arc::default(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::Acquire)
    }

    pub fn set_open(&self, open: bool) {
        self.open.store(open, Ordering::Release);
    }
}

#[derive(Resource)]
pub struct GameServerConfig {
    pub world_name: String,
    pub is_solo: bool,
    /// Counts the saves written and failed, for the client that runs this server in its own
    /// process.
    pub saves: Option<SaveCounter>,
    /// The player of a solo world, when the client knows it: then only that player has the
    /// rights of the solo player (an operator, stopping and saving the server, no chat limit),
    /// others join only while the world is open to friends, and see at most
    /// [`FRIEND_RENDER_DISTANCE`]. `None`: every player of a solo server has them.
    pub solo_host: Option<SoloHost>,
    /// The largest render distance a player may ask for, in chunks.
    pub max_render_distance: u32,
    /// The most players connected at once, at most `MAX_PLAYERS`.
    pub max_players: usize,
    /// What a new world is made with: ignored for a world that already exists.
    pub new_world: NewWorldSettings,
    /// Who may join: anyone by the name it gives, or the accounts of a hub. A solo world is
    /// always `Offline`.
    pub auth: ServerAuth,
    /// Whether the server reads the content files of its assets, or keeps the content of its
    /// process.
    pub content: ContentSource,
    /// Whether the server runs the mods of the packs.
    pub mods: ModSource,
}

impl GameServerConfig {
    /// Whether `client` has the rights of the solo player: the player of a solo world.
    pub fn is_owner(&self, client: u64) -> bool {
        self.is_solo
            && self
                .solo_host
                .as_ref()
                .is_none_or(|solo| solo.host == client)
    }

    /// Whether `client` may join: anyone but on a solo world, which takes its player, and
    /// friends while it is open to them.
    pub fn admits(&self, client: u64) -> bool {
        match &self.solo_host {
            Some(solo) if self.is_solo => solo.host == client || solo.is_open(),
            _ => true,
        }
    }

    /// The largest render distance `client` may ask for.
    pub fn max_render_distance_of(&self, client: u64) -> u32 {
        match &self.solo_host {
            Some(solo) if self.is_solo && solo.host != client => {
                self.max_render_distance.min(FRIEND_RENDER_DISTANCE)
            }
            _ => self.max_render_distance,
        }
    }
}

/// Where a server takes the mods it runs from: the components (`gameplay.wasm`) of the packs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ModSource {
    /// No mod runs: the tests, which do not build the mods.
    #[default]
    Off,
    /// The packs beside the content files of the base game, in `<assets>/content/`.
    Packs,
    /// The packs of this folder: for the tests that run a mod on a game whose assets they
    /// cannot add a pack to.
    Folder(std::path::PathBuf),
    /// The packs beside the content files of the base game that a world's manifest turns on
    /// (`ActiveFeatures::enabled_packs`), by id: their content is the one to read
    /// (`Content::load_packs_filtered`). The server still runs the mods of every pack of the
    /// folder, as `Packs`, until the mods are selected too.
    SelectedPacks(Vec<String>),
}

/// Where a server takes the properties of its blocks and items from. The content is shared by
/// every server and client of the process (`content::install`), so the tests, which run many
/// of them at once, keep the one the process started with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContentSource {
    /// The content the process started with (`content::start`); `/reload` is refused.
    #[default]
    Initial,
    /// The content files of `<assets>/content/rustcraft/`, read at start and on `/reload`.
    Files,
    /// The same, read again too whenever one of them is saved.
    WatchedFiles,
}

/// How a server knows who its players are.
#[derive(Clone, Debug, Default)]
pub enum ServerAuth {
    /// A player is who it says it is: today's behaviour, for servers among friends.
    #[default]
    Offline,
    /// A player proves its account with a certificate of this hub.
    Hub(HubTrust),
}

/// What a server trusts of its hub: the keys that sign the certificates, and the certificates
/// revoked since, which a thread keeps up to date.
#[derive(Clone, Debug)]
pub struct HubTrust {
    /// The URL of the hub without its trailing `/`, sent to the clients in the challenge.
    pub url: String,
    /// The addresses players reach this server at (`--public-address`), normalized: a proof
    /// made for another address is refused.
    pub addresses: Vec<String>,
    /// The accepted keys of the hub, with their ids.
    pub keys: Vec<(u8, ed25519_dalek::VerifyingKey)>,
    /// The ids of the revoked certificates.
    pub revoked: Arc<RwLock<HashSet<uuid::Uuid>>>,
}

/// What a new world is made with where the player chose it, as the command line of a dedicated
/// server does. What is `None` is left to the game: a random seed, and the default type, mode
/// and difficulty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NewWorldSettings {
    pub seed: Option<u32>,
    pub generation: Option<WorldGenSettings>,
    pub game_mode: Option<GameMode>,
    pub difficulty: Option<Difficulty>,
}

impl NewWorldSettings {
    /// Whether nothing was chosen.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}
