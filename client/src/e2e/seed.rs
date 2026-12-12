//! The game folder a test starts the client with.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::thread;
use web_time::{Duration, SystemTime};

use bevy::prelude::{Transform, Vec3};
use server::WorldGenerator;
use shared::players::progress::{Achievement, FirstStep};
use shared::players::Player;
use shared::world::{ItemId, ItemStack};
use tempfile::TempDir;

use crate::constants::{INTERFACE_SETTINGS_PATH, SAVE_PATH, SERVER_LIST_SAVE_NAME};
use crate::network::solo_player::solo_player_id;
use crate::network::status::ServerStatus;
use crate::network::TEST_PACKS_FOLDER;
use crate::ui::menus::servers::{ServerItem, OFFICIAL_OFFERED_PATH};

/// The status of the server at `ip` without the network, as tests ask it: two servers online,
/// one of another version, one offline, one host that does not resolve, one more online for a
/// changed address, and one address that is not one; anything else is offline.
pub fn fixed_status(ip: &str) -> ServerStatus {
    let online = |players, max_players, ms| ServerStatus::Online {
        players,
        max_players,
        latency: Duration::from_millis(ms),
    };
    match ip {
        "10.0.0.1:8000" => online(3, 20, 42),
        "10.0.0.2" => online(18, 20, 180),
        "10.0.0.3:8000" => ServerStatus::Incompatible,
        "nowhere.invalid" => ServerStatus::UnknownHost,
        "10.0.0.9" => online(1, 8, 20),
        "10.0.0.5:0" => ServerStatus::BadAddress,
        _ => ServerStatus::Offline,
    }
}

/// `fixed_status`, answered after 300 ms: long enough to see the servers pinging.
pub fn slow_status(ip: &str) -> ServerStatus {
    thread::sleep(Duration::from_millis(300));
    fixed_status(ip)
}

/// A temporary game folder, deleted when its last clone is dropped.
#[derive(Clone)]
pub struct GameFolder {
    dir: Arc<TempDir>,
}

impl GameFolder {
    /// Without the hints of the first minutes, unless `with_file` writes other settings.
    pub fn new() -> Self {
        let folder = Self {
            dir: Arc::new(TempDir::new().expect("a temporary game folder")),
        };
        folder.with_file(INTERFACE_SETTINGS_PATH, "(hints: Off)")
    }

    /// A temporary game folder in `parent`, such as a folder on the disk the game saves to.
    pub fn new_in(parent: &Path) -> Self {
        Self {
            dir: Arc::new(TempDir::new_in(parent).expect("a temporary game folder")),
        }
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Adds a file to the game folder, such as a settings file.
    pub fn with_file(self, name: &str, contents: &str) -> Self {
        let path = self.path().join(name);
        fs::create_dir_all(path.parent().expect("a folder")).expect("its folder");
        fs::write(path, contents).expect("a file in the game folder");
        self
    }

    /// Adds a saved world, with a fixed seed so that journeys are repeatable.
    pub fn with_world(self, name: &str) -> Self {
        self.with_played_world(name, 0, Duration::ZERO)
    }

    /// Adds a saved world like `with_world`, with no hostile mob: in a test slowed down by the load
    /// of the full suite, night falls and a Stumpling may kill the player, or stand in its view.
    pub fn with_peaceful_world(self, name: &str) -> Self {
        let folder = self.with_world(name);
        let path = folder.path().join(SAVE_PATH).join(name).join("world.ron");
        let meta = fs::read_to_string(&path).expect("a world.ron");
        let peaceful = meta.replace(", mobs: {}", ", mobs: {}, difficulty: Peaceful");
        assert_ne!(peaceful, meta, "the world.ron of `with_world` changed");
        fs::write(&path, peaceful).expect("a world.ron");
        folder
    }

    /// Adds a saved world like `with_world`, at the game time `time`, last played `played_ago`:
    /// its `world.ron` was last modified then.
    pub fn with_played_world(self, name: &str, time: u64, played_ago: Duration) -> Self {
        self.with_seeded_world(name, 42, time, played_ago)
    }

    /// Adds a saved world like `with_played_world`, of the seed `seed`.
    pub fn with_seeded_world(self, name: &str, seed: u32, time: u64, played_ago: Duration) -> Self {
        let world = self.path().join(SAVE_PATH).join(name);
        fs::create_dir_all(&world).expect("a world folder");
        let meta = format!(
            "(format_version: 2, name: {name:?}, seed: ({seed}), time: {time}, mobs: {{}})"
        );
        let path = world.join("world.ron");
        fs::write(&path, meta).expect("a world.ron");
        fs::File::options()
            .write(true)
            .open(&path)
            .and_then(|file| file.set_modified(SystemTime::now() - played_ago))
            .expect("the date of a world.ron");
        self
    }

    /// Adds a copy of the world folder `source` as the world `name`.
    pub fn with_world_copy(self, name: &str, source: &Path) -> Self {
        fn copy(from: &Path, to: &Path) {
            fs::create_dir_all(to).expect("a world folder");
            for entry in fs::read_dir(from).expect("a world to copy") {
                let entry = entry.expect("an entry of a world");
                let target = to.join(entry.file_name());
                if entry.file_type().expect("a file type").is_dir() {
                    copy(&entry.path(), &target);
                } else {
                    fs::copy(entry.path(), target).expect("a file of a world");
                }
            }
        }
        copy(source, &self.path().join(SAVE_PATH).join(name));
        self
    }

    /// Adds a world whose `world.ron` cannot be read: the server stops on it.
    pub fn with_broken_world(self, name: &str) -> Self {
        let world = self.path().join(SAVE_PATH).join(name);
        fs::create_dir_all(&world).expect("a world folder");
        fs::write(world.join("world.ron"), "not ron").expect("a world.ron");
        self
    }

    /// Saves the inventory of `player` in `world`, a world of the seed 42 as `with_world` makes
    /// them, standing at its spawn: each item is `(slot, item, count)`.
    pub fn with_items(self, world: &str, player: &str, items: &[(u32, ItemId, u32)]) -> Self {
        self.with_player(world, player, |saved| {
            for &(slot, item_id, nb) in items {
                let item_type = item_id.get_default_type();
                saved.inventory.inner.insert(
                    slot,
                    ItemStack {
                        item_id,
                        item_type,
                        nb,
                    },
                );
            }
        })
    }

    /// Saves `player`, the solo player of this computer, in `world`, at (0, 80, 0) with nothing,
    /// as `edit` changes it.
    pub fn with_player(self, world: &str, player: &str, edit: impl FnOnce(&mut Player)) -> Self {
        let id = solo_player_id();
        let mut saved = Player::new(
            id,
            player.to_string(),
            WorldGenerator::new(42).spawn_position(),
            Transform::default(),
        );
        saved.progress.achievements = Achievement::ALL.to_vec();
        saved.progress.steps = FirstStep::ALL.to_vec();
        edit(&mut saved);
        let players = self.path().join(SAVE_PATH).join(world).join("players");
        fs::create_dir_all(&players).expect("a players folder");
        let data = ron::ser::to_string(&saved).expect("a serialised player");
        fs::write(players.join(format!("{id}.ron")), data).expect("a player file");
        self
    }

    /// Saves the solo player, named `player`, of `world` standing at `position`, with nothing
    /// in hand.
    pub fn with_player_at(self, world: &str, player: &str, position: Vec3) -> Self {
        let id = solo_player_id();
        let saved = Player::new(id, player.to_string(), position, Transform::default());
        let players = self.path().join(SAVE_PATH).join(world).join("players");
        fs::create_dir_all(&players).expect("a players folder");
        let data = ron::ser::to_string(&saved).expect("a serialised player");
        fs::write(players.join(format!("{id}.ron")), data).expect("a player file");
        self
    }

    /// Adds the mod of the server's probe pack, whose `/probe` builds what a test needs
    /// (`server/tests/fixtures/packs/probe`), for the solo server to run.
    pub fn with_probe(self) -> Self {
        server::mods::testing::copy_mod("probe", &self.path().join(TEST_PACKS_FOLDER));
        self
    }

    /// Saves the server list, as `(name, ip)` pairs, with the official server already offered:
    /// the list stays as it is.
    pub fn with_servers(self, servers: &[(&str, &str)]) -> Self {
        let list: Vec<ServerItem> = servers
            .iter()
            .map(|(name, ip)| ServerItem {
                name: name.to_string(),
                ip: ip.to_string(),
            })
            .collect();
        let data = ron::ser::to_string(&list).expect("a serialised server list");
        fs::write(self.path().join(SERVER_LIST_SAVE_NAME), data).expect("a servers.ron");
        fs::write(self.path().join(OFFICIAL_OFFERED_PATH), "").expect("a servers.official");
        self
    }

    /// Saves the servers that `fixed_status` knows: `Survival` and `Creative` online, `Old
    /// friends` of another version, `Friends` offline and `Typo`, whose host does not resolve.
    pub fn with_status_servers(self) -> Self {
        self.with_servers(&[
            ("Survival", "10.0.0.1:8000"),
            ("Creative", "10.0.0.2"),
            ("Old friends", "10.0.0.3:8000"),
            ("Friends", "10.0.0.4:8000"),
            ("Typo", "nowhere.invalid"),
        ])
    }
}
