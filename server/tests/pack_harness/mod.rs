#![allow(dead_code)]
//! The harness of the tests of the packs: a temporary game folder holding the content of the
//! game and one pack, a real server on it, and a client that talks to it. Each test binary
//! uses a part of it.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use bevy::math::{IVec3, Vec3};
use bevy::transform::components::Transform;
use bevy_renet::netcode::{ClientAuthentication, NetcodeClientTransport};
use bevy_renet::RenetClient;
use server::mods::{is_time_warning, reserved_of, ModLimits, Mods};
use server::{ServerWorldMap, WorldGenerator};
use shared::content::{install, Content};
use shared::messages::{
    AuthRegisterRequest, ChatMessageRequest, ClientToServerMessage, NetworkAction,
    PlayerFrameInput, ServerToClientMessage,
};
use shared::players::game_mode::GameMode;
use shared::players::Player;
use shared::world::{BlockId, ChunkMap};
use shared::{
    game_message_to_payload, get_shared_renet_config, payload_to_game_message,
    ChannelResolvableExt, ContentSource, GameFolderPaths, GameServerConfig, ModSource,
    NewWorldSettings, PROTOCOL_HASH,
};

/// What a wait gives up after: a hang, never a loaded machine, is that slow
/// (`docs/how-to/run-the-tests.md`, "A loaded machine").
pub const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
/// The id the server gives the client of the tests, and so the stem of its player's file.
pub const CLIENT_ID: u64 = 7;
/// The name of the world of the tests.
pub const WORLD: &str = "abyss";

/// The limits of the mods these tests start themselves: the engine's, without its time budgets.
/// Past those, the operators are only warned, the mod never cut nor disabled; and a machine
/// loaded with other tests passes them (an init of 1013 ms for 1000, a tick of 20 ms), which the
/// tests that expect no notice failed on. The time of the Abyss's init is timed by
/// `the_gameplay_init_takes_under_400_ms`, on a quiet machine.
pub fn untimed_limits() -> ModLimits {
    ModLimits {
        tick_ms: u64::MAX,
        average_ms: f64::MAX,
        load_ms: u64::MAX,
        generate_ms: u64::MAX,
        ..ModLimits::default()
    }
}

/// The folder of the content files of the source tree.
pub fn source_content() -> PathBuf {
    shared::paths::source_assets().join("content")
}

/// A temporary game folder whose assets hold the content files of the game and the pack in
/// `source` as `pack`, with its `gameplay.wasm` and `worldgen.wasm` (those it has). Panics when
/// they are not built.
pub fn game_folder(source: &Path, pack: &str) -> (tempfile::TempDir, GameFolderPaths) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = GameFolderPaths {
        game_folder_path: tmp.path().to_path_buf(),
        assets_folder_path: tmp.path().join("assets"),
    };
    let content = paths.assets_folder_path.join("content");
    for (name, from) in [
        ("rustcraft", source_content().join("rustcraft")),
        (pack, source.to_path_buf()),
    ] {
        let to = content.join(name);
        std::fs::create_dir_all(&to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let path = entry.unwrap().path();
            // its content files and its manifest
            if path.extension().is_some_and(|ext| ext == "ron")
                || path
                    .file_name()
                    .is_some_and(shared::content::manifest::is_manifest_file)
            {
                std::fs::copy(&path, to.join(path.file_name().unwrap())).unwrap();
            }
        }
    }
    server::mods::testing::assert_built(source);
    for wasm in ["gameplay.wasm", "worldgen.wasm"] {
        if source.join(wasm).is_file() {
            std::fs::copy(source.join(wasm), content.join(pack).join(wasm)).unwrap();
        }
    }
    (tmp, paths)
}

pub struct TestClient {
    pub client: RenetClient,
    pub transport: NetcodeClientTransport,
    pub inbox: Vec<ServerToClientMessage>,
    pub players: server::testing::PlayerViews,
    mob_batches: shared::messages::mob::MobUnbatcher,
    pub last_pump: Instant,
    /// The chunks the server sent, kept up to date by its updates.
    pub world: ChunkMap,
    /// The time of the last input sent.
    pub time_ms: u64,
}

impl TestClient {
    /// Connects, then joins as `username`.
    pub fn join(server_addr: std::net::SocketAddr, username: &str) -> Self {
        let authentication = ClientAuthentication::Unsecure {
            server_addr,
            client_id: CLIENT_ID,
            user_data: None,
            protocol_id: PROTOCOL_HASH,
        };
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap();
        let mut client = Self {
            client: RenetClient::new(get_shared_renet_config()),
            transport: NetcodeClientTransport::new(now, authentication, socket).unwrap(),
            inbox: Vec::new(),
            players: server::testing::PlayerViews::new(CLIENT_ID),
            mob_batches: Default::default(),
            last_pump: Instant::now(),
            world: ChunkMap::default(),
            time_ms: 0,
        };
        let start = Instant::now();
        while !client.client.is_connected() {
            assert!(start.elapsed() < WAIT_TIMEOUT, "the client did not connect");
            client.pump();
        }
        client.send(ClientToServerMessage::AuthRegisterRequest(
            AuthRegisterRequest {
                username: username.to_string(),
                render_distance: 2,
                skin: Default::default(),
                proof: None,
                chunk_cache: false,
            },
        ));
        // joined once sent the content
        client.wait_for("the content", |m| {
            matches!(m, ServerToClientMessage::Content(_)).then_some(())
        });
        client
    }

    pub fn pump(&mut self) {
        let dt = self.last_pump.elapsed();
        self.last_pump = Instant::now();
        self.client.update(dt);
        if self.transport.update(dt, &mut self.client).is_ok() {
            for channel in server::testing::STC_READ_ORDER {
                while let Some(payload) = self.client.receive_message(channel) {
                    let message: ServerToClientMessage = payload_to_game_message(&payload).unwrap();
                    self.apply_to_world(&message);
                    self.players.read(&message);
                    self.inbox.extend(self.mob_batches.unbatch(message));
                }
            }
            let _ = self.transport.send_packets(&mut self.client);
        }
        thread::sleep(Duration::from_millis(5));
    }

    pub fn apply_to_world(&mut self, message: &ServerToClientMessage) {
        match message {
            ServerToClientMessage::WorldUpdate(update) => {
                for (pos, chunk) in &update.new_map {
                    self.world.insert_chunk(*pos, chunk.clone());
                }
            }
            ServerToClientMessage::BlockUpdates(updates) => {
                for update in &updates.updates {
                    match update.block {
                        Some(block) => self.world.set_block(update.position, block),
                        None => {
                            self.world.remove_block(update.position);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    pub fn send(&mut self, message: ClientToServerMessage) {
        let channel = message.get_channel_id();
        self.client
            .send_message(channel, game_message_to_payload(message));
    }

    /// Pumps until a view of a player accepted by `pick` is told (`PlayerViews`), takes it from
    /// the queue and returns what `pick` extracted. Fails the test after `WAIT_TIMEOUT`.
    pub fn wait_for_player<T>(
        &mut self,
        what: &str,
        mut pick: impl FnMut(&server::testing::PlayerView) -> Option<T>,
    ) -> T {
        let start = Instant::now();
        loop {
            if let Some(found) = self.players.take(&mut pick) {
                return found;
            }
            assert!(
                start.elapsed() < WAIT_TIMEOUT,
                "timed out waiting for {what}"
            );
            self.pump();
        }
    }

    /// Pumps until a message accepted by `pick` arrives, and removes it from the inbox.
    pub fn wait_for<T>(
        &mut self,
        what: &str,
        mut pick: impl FnMut(&ServerToClientMessage) -> Option<T>,
    ) -> T {
        let start = Instant::now();
        loop {
            if let Some(index) = self.inbox.iter().position(|m| pick(m).is_some()) {
                return pick(&self.inbox.remove(index)).unwrap();
            }
            assert!(
                start.elapsed() < WAIT_TIMEOUT,
                "timed out waiting for {what}"
            );
            self.pump();
        }
    }

    /// The next chat message of the server: the answers to the commands, the lines of the
    /// mods and the notices, but the warnings of a mod over its time (`is_time_warning`).
    pub fn wait_for_chat(&mut self) -> String {
        self.wait_for("a chat message of the server", |m| match m {
            ServerToClientMessage::ChatMessage(message)
                if message.author == "Server" && !is_time_warning(&message.content) =>
            {
                Some(message.content.clone())
            }
            _ => None,
        })
    }

    /// Sends `line`, and returns the answer of the server.
    pub fn ask(&mut self, line: &str) -> String {
        self.send(ClientToServerMessage::ChatMessage(ChatMessageRequest {
            content: line.to_string(),
        }));
        self.wait_for_chat()
    }

    /// Pumps until `done` holds of the world the client was sent.
    pub fn wait_for_world(&mut self, what: &str, done: impl Fn(&ChunkMap) -> bool) {
        let start = Instant::now();
        while !done(&self.world) {
            assert!(
                start.elapsed() < WAIT_TIMEOUT,
                "timed out waiting for {what}"
            );
            self.pump();
        }
    }

    /// A right click with the camera `camera`, slot 0 selected, then its release. Returns the
    /// time of the click.
    pub fn right_click(&mut self, camera: Transform) -> u64 {
        let click = self.input(PlayerFrameInput {
            delta_ms: 16,
            inputs: [NetworkAction::RightClick].into(),
            camera,
            hotbar_slot: 0,
            ..Default::default()
        });
        self.input(PlayerFrameInput {
            delta_ms: 16,
            camera,
            ..Default::default()
        });
        click
    }

    /// Sends `input`, and returns its time.
    pub fn input(&mut self, input: PlayerFrameInput) -> u64 {
        self.time_ms += 1;
        let time_ms = self.time_ms;
        self.send(ClientToServerMessage::PlayerInputs(vec![
            PlayerFrameInput { time_ms, ..input },
        ]));
        time_ms
    }

    /// Leaves, which stops the solo server.
    pub fn exit(mut self, server: thread::JoinHandle<()>) {
        self.send(ClientToServerMessage::Exit);
        let _ = self.transport.send_packets(&mut self.client);
        let start = Instant::now();
        while !server.is_finished() {
            assert!(start.elapsed() < WAIT_TIMEOUT, "the server did not stop");
            thread::sleep(Duration::from_millis(5));
        }
        server.join().unwrap();
    }
}

/// Starts a solo server of a new world of `seed` in `paths`, which watches its content files and
/// runs its packs' mods.
pub fn start_server(
    paths: &GameFolderPaths,
    seed: u32,
) -> (std::net::SocketAddr, thread::JoinHandle<()>) {
    let socket =
        server::acquire_local_ephemeral_udp_socket(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
    let addr = socket.local_addr().unwrap();
    server::testing::generation_at_full_priority();
    let config = GameServerConfig {
        world_name: WORLD.to_string(),
        is_solo: true,
        solo_host: None,
        saves: None,
        max_render_distance: 2,
        max_players: shared::MAX_PLAYERS,
        new_world: NewWorldSettings {
            seed: Some(seed),
            ..Default::default()
        },
        auth: Default::default(),
        content: ContentSource::WatchedFiles,
        mods: ModSource::Packs,
    };
    let paths = paths.clone();
    (
        addr,
        thread::spawn(move || server::init(socket, config, paths).unwrap()),
    )
}

/// Where `/locate place` puts the pack's `place` in the world of `paths`: the centre of its mouth, at
/// the height of the surface block over it.
pub fn locate(paths: &GameFolderPaths, seed: u32, place: &str) -> IVec3 {
    let (addr, server) = start_server(paths, seed);
    let mut client = TestClient::join(addr, "delver");
    let answer = client.ask(&format!("/locate {place}"));
    client.exit(server);
    let at: Vec<i32> = answer
        .strip_prefix(&format!("The nearest {place} is at "))
        .and_then(|rest| rest.split(',').next())
        .unwrap_or_else(|| panic!("{answer}"))
        .split_whitespace()
        .map(|word| word.parse().unwrap())
        .collect();
    IVec3::new(at[0], at[1], at[2])
}

/// The generator of the world of `seed`, with the worldgen mods of the packs of `paths`, made
/// as the server makes it.
pub fn generator(paths: &GameFolderPaths, seed: u32) -> WorldGenerator {
    generator_and_mods(paths, seed).0
}

/// `generator`, with the mods whose notices tell what befell its worldgen mods.
pub fn generator_and_mods(paths: &GameFolderPaths, seed: u32) -> (WorldGenerator, Mods) {
    let generator = WorldGenerator::new(seed);
    let packs = paths.assets_folder_path.join("content");
    let settings = shared::world::WorldGenSettings::default();
    let mut mods = Mods::start_with(Some(&packs), untimed_limits(), seed, &settings);
    let terrain = generator.terrain().clone();
    let bottom = generator.underground().bottom();
    let worldgen = mods
        .worldgen(terrain, seed, bottom, reserved_of(&generator))
        .expect("the Abyss's worldgen");
    assert!(mods.take_notices().is_empty(), "the worldgen loaded");
    (generator.with_mods(worldgen), mods)
}

/// The block at `at` in the world `generator` makes, `None` for air.
pub fn block_at(generator: &WorldGenerator, at: IVec3) -> Option<BlockId> {
    let chunk = generator.generate_chunk(at.div_euclid(IVec3::splat(16)));
    chunk.get(at.rem_euclid(IVec3::splat(16))).map(|b| b.id)
}

pub fn named(name: &str) -> BlockId {
    BlockId::from_name(name).unwrap_or_else(|| panic!("the block {name}"))
}

/// Puts the player of the tests at `at` for its next join, flying in creative with nothing in
/// its inventory: its file in the world says so. The game has no command that moves a player.
pub fn put_player(paths: &GameFolderPaths, at: Vec3) {
    let mut player = Player::new(CLIENT_ID, "delver".into(), at, Transform::default());
    player.game_mode = GameMode::Creative;
    player.is_flying = true;
    player.on_ground = false;
    let players = paths
        .game_folder_path
        .join("saves")
        .join(WORLD)
        .join("players");
    std::fs::create_dir_all(&players).unwrap();
    std::fs::write(
        players.join(format!("{CLIENT_ID}.ron")),
        ron::ser::to_string(&player).unwrap(),
    )
    .unwrap();
}

/// Starts the server of `paths` with the player of the tests at `at`, and joins it.
pub fn join_at(
    paths: &GameFolderPaths,
    seed: u32,
    at: Vec3,
) -> (TestClient, thread::JoinHandle<()>) {
    put_player(paths, at);
    let (addr, server) = start_server(paths, seed);
    (TestClient::join(addr, "delver"), server)
}

/// A camera at `eye` looking straight up, or straight down.
pub fn camera(eye: Vec3, up: bool) -> Transform {
    let towards = if up { Vec3::Y } else { Vec3::NEG_Y };
    Transform::from_translation(eye).looking_at(eye + towards, Vec3::Z)
}

pub fn block_of(world: &ChunkMap, at: IVec3) -> Option<BlockId> {
    world.get_block(at).map(|block| block.id)
}

/// Replaces the `gameplay.wasm` of the Abyss in `paths` with itself, as `build-mods.sh` puts a
/// new one: written aside, then renamed. The server reloads a mod whose bytes changed only, so a
/// custom section, which changes nothing the component does, is added to it each time.
pub fn reload_gameplay(paths: &GameFolderPaths) {
    let pack = paths.assets_folder_path.join("content").join("abyss");
    let mut bytes = std::fs::read(pack.join("gameplay.wasm")).unwrap();
    // id 0, the size of what follows, then the name `reload` and nothing
    bytes.extend_from_slice(&[0, 7, 6]);
    bytes.extend_from_slice(b"reload");
    std::fs::write(pack.join("gameplay.wasm.tmp"), bytes).unwrap();
    std::fs::rename(pack.join("gameplay.wasm.tmp"), pack.join("gameplay.wasm")).unwrap();
}

/// Waits for the chat line that tells the Abyss's mod was reloaded.
pub fn wait_for_reload(client: &mut TestClient) {
    loop {
        let line = client.wait_for_chat();
        assert!(!line.starts_with("Mod abyss not"), "{line}");
        if line == "Mod abyss reloaded" {
            return;
        }
    }
}

/// The content of the game and of the Abyss installed, as the servers of the other tests install
/// it, the Abyss's mod loaded on it (on the ground of seed 0, as no server set its seed), and a
/// world whose chunks around the blocks `min..=max` are loaded and empty.
pub fn pack_and_world(paths: &GameFolderPaths, min: IVec3, max: IVec3) -> (Mods, ServerWorldMap) {
    let content = paths.assets_folder_path.join("content");
    let (loaded, ..) = Content::load_packs(&content.join("rustcraft"), None).unwrap();
    install(loaded);
    let mods = Mods::start(Some(&content), untimed_limits());
    let world_map = ServerWorldMap {
        chunks: ChunkMap::with_loaded_region(min, max),
        ..Default::default()
    };
    (mods, world_map)
}
