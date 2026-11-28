//! The Abyss pack (`data/content/abyss`) on a new world of seed 7: its gameplay finds the shaft
//! for `/locate abyss`, through a real server, and its worldgen carves it into the chunks there,
//! through the generator the server makes. Each test copies the content files of the game and of
//! the pack, with the pack's built `.wasm`, into a temporary assets folder, and installs the same
//! content, so that they can share their process. The `.wasm` are built by `just build-mods`,
//! which `just test` and `just check` run first.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use bevy::math::IVec3;
use bevy_renet::netcode::{ClientAuthentication, NetcodeClientTransport};
use bevy_renet::RenetClient;
use server::mods::{ModLimits, Mods};
use server::WorldGenerator;
use shared::messages::{
    AuthRegisterRequest, ChatMessageRequest, ClientToServerMessage, ServerToClientMessage,
};
use shared::world::BlockId;
use shared::{
    game_message_to_payload, get_shared_renet_config, payload_to_game_message,
    ChannelResolvableExt, ContentSource, GameFolderPaths, GameServerConfig, ModSource,
    NewWorldSettings, PROTOCOL_ID, STC_AUTH_CHANNEL, STC_CHUNK_DATA_CHANNEL, STC_STANDARD_CHANNEL,
};

const SEED: u32 = 7;
const WAIT_TIMEOUT: Duration = Duration::from_secs(20);

/// The folder of the content files of the source tree.
fn source_content() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/content")
}

/// A temporary game folder whose assets hold the content files of the game and the Abyss pack,
/// with its `gameplay.wasm` and `worldgen.wasm`. Panics when they are not built.
fn game_folder() -> (tempfile::TempDir, GameFolderPaths) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = GameFolderPaths {
        game_folder_path: tmp.path().to_path_buf(),
        assets_folder_path: tmp.path().join("assets"),
    };
    let content = paths.assets_folder_path.join("content");
    for pack in ["rustcraft", "abyss"] {
        let to = content.join(pack);
        std::fs::create_dir_all(&to).unwrap();
        for entry in std::fs::read_dir(source_content().join(pack)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|ext| ext == "ron") {
                std::fs::copy(&path, to.join(path.file_name().unwrap())).unwrap();
            }
        }
    }
    for wasm in ["gameplay.wasm", "worldgen.wasm"] {
        let built = source_content().join("abyss").join(wasm);
        assert!(
            built.is_file(),
            "{} is not built: run just build-mods",
            built.display()
        );
        std::fs::copy(&built, content.join("abyss").join(wasm)).unwrap();
    }
    (tmp, paths)
}

struct TestClient {
    client: RenetClient,
    transport: NetcodeClientTransport,
    inbox: Vec<ServerToClientMessage>,
    last_pump: Instant,
}

impl TestClient {
    /// Connects, then joins as `username`.
    fn join(server_addr: std::net::SocketAddr, username: &str) -> Self {
        let authentication = ClientAuthentication::Unsecure {
            server_addr,
            client_id: 7,
            user_data: None,
            protocol_id: PROTOCOL_ID,
        };
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap();
        let mut client = Self {
            client: RenetClient::new(get_shared_renet_config()),
            transport: NetcodeClientTransport::new(now, authentication, socket).unwrap(),
            inbox: Vec::new(),
            last_pump: Instant::now(),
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
            },
        ));
        // joined once sent the content
        client.wait_for("the content", |m| {
            matches!(m, ServerToClientMessage::Content(_)).then_some(())
        });
        client
    }

    fn pump(&mut self) {
        let dt = self.last_pump.elapsed();
        self.last_pump = Instant::now();
        self.client.update(dt);
        if self.transport.update(dt, &mut self.client).is_ok() {
            for channel in [
                STC_STANDARD_CHANNEL,
                STC_CHUNK_DATA_CHANNEL,
                STC_AUTH_CHANNEL,
            ] {
                while let Some(payload) = self.client.receive_message(channel) {
                    self.inbox.push(payload_to_game_message(&payload).unwrap());
                }
            }
            let _ = self.transport.send_packets(&mut self.client);
        }
        thread::sleep(Duration::from_millis(5));
    }

    fn send(&mut self, message: ClientToServerMessage) {
        let channel = message.get_channel_id();
        self.client
            .send_message(channel, game_message_to_payload(message));
    }

    /// Pumps until a message accepted by `pick` arrives, and removes it from the inbox.
    fn wait_for<T>(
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

    /// Sends `line`, and returns the answer of the server.
    fn ask(&mut self, line: &str) -> String {
        self.send(ClientToServerMessage::ChatMessage(ChatMessageRequest {
            content: line.to_string(),
        }));
        self.wait_for("a chat message of the server", |m| match m {
            ServerToClientMessage::ChatMessage(message) if message.author == "Server" => {
                Some(message.content.clone())
            }
            _ => None,
        })
    }

    /// Leaves, which stops the solo server.
    fn exit(mut self, server: thread::JoinHandle<()>) {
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

/// Starts a solo server of a new world of `SEED` in `paths`, which reads its content files and
/// runs its packs' mods.
fn start_server(paths: &GameFolderPaths) -> (std::net::SocketAddr, thread::JoinHandle<()>) {
    let socket =
        server::acquire_local_ephemeral_udp_socket(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
    let addr = socket.local_addr().unwrap();
    let config = GameServerConfig {
        world_name: "abyss".to_string(),
        is_solo: true,
        saves: None,
        max_render_distance: 2,
        max_players: shared::MAX_PLAYERS,
        new_world: NewWorldSettings {
            seed: Some(SEED),
            ..Default::default()
        },
        auth: Default::default(),
        content: ContentSource::Files,
        mods: ModSource::Packs,
    };
    let paths = paths.clone();
    (
        addr,
        thread::spawn(move || server::init(socket, config, paths).unwrap()),
    )
}

/// Where `/locate abyss` puts the shaft in the world of `paths`: the centre of its mouth, at
/// the height of the surface block over it.
fn locate_abyss(paths: &GameFolderPaths) -> IVec3 {
    let (addr, server) = start_server(paths);
    let mut client = TestClient::join(addr, "delver");
    let answer = client.ask("/locate abyss");
    client.exit(server);
    let at: Vec<i32> = answer
        .strip_prefix("The nearest abyss is at ")
        .and_then(|rest| rest.split(',').next())
        .unwrap_or_else(|| panic!("{answer}"))
        .split_whitespace()
        .map(|word| word.parse().unwrap())
        .collect();
    IVec3::new(at[0], at[1], at[2])
}

/// The generator of the world of `SEED`, with the worldgen mods of the packs of `paths`, made
/// as the server makes it.
fn generator(paths: &GameFolderPaths) -> WorldGenerator {
    let generator = WorldGenerator::new(SEED);
    let packs = paths.assets_folder_path.join("content");
    let mut mods = Mods::start(Some(&packs), ModLimits::default());
    let terrain = generator.terrain().clone();
    let bottom = generator.underground().bottom();
    let worldgen = mods
        .worldgen(terrain, SEED, bottom)
        .expect("the Abyss's worldgen");
    assert!(mods.take_notices().is_empty(), "the worldgen loaded");
    generator.with_mods(worldgen)
}

/// The block at `at` in the world `generator` makes, `None` for air.
fn block_at(generator: &WorldGenerator, at: IVec3) -> Option<BlockId> {
    let chunk = generator.generate_chunk(at.div_euclid(IVec3::splat(16)));
    chunk.get(at.rem_euclid(IVec3::splat(16))).map(|b| b.id)
}

fn named(name: &str) -> BlockId {
    BlockId::from_name(name).unwrap_or_else(|| panic!("the block {name}"))
}

/// The blocks of the cells of the shaft under `top`, from 7 blocks around its centre down to
/// 51 blocks below `top`, chunk by chunk.
fn shaft_cells(generator: &WorldGenerator, top: IVec3) -> Vec<(IVec3, Option<BlockId>)> {
    let (min, max) = (top - IVec3::new(7, 51, 7), top + IVec3::new(7, -1, 7));
    let (first, last) = (
        min.div_euclid(IVec3::splat(16)),
        max.div_euclid(IVec3::splat(16)),
    );
    let mut cells = Vec::new();
    for cx in first.x..=last.x {
        for cy in first.y..=last.y {
            for cz in first.z..=last.z {
                let chunk_pos = IVec3::new(cx, cy, cz);
                let chunk = generator.generate_chunk(chunk_pos);
                for x in 0..16 {
                    for y in 0..16 {
                        for z in 0..16 {
                            let local = IVec3::new(x, y, z);
                            let at = chunk_pos * 16 + local;
                            if at.cmpge(min).all() && at.cmple(max).all() {
                                cells.push((at, chunk.get(local).map(|b| b.id)));
                            }
                        }
                    }
                }
            }
        }
    }
    cells
}

#[test]
fn locate_abyss_points_at_a_sealed_shaft() {
    let (_tmp, paths) = game_folder();
    let top = locate_abyss(&paths);
    let distance = (top.x as f32).hypot(top.z as f32);
    assert!((160.0..=320.0).contains(&distance), "{top}");
    assert!((64..=110).contains(&top.y), "{top}");

    let generator = generator(&paths);
    let at = |dx, dy| block_at(&generator, top + IVec3::new(dx, dy, 0));
    assert_eq!(at(0, -1), Some(named("abyss_seal")));
    assert_eq!(at(0, -10), None, "air in the shaft");
    assert_eq!(at(7, -10), Some(named("abyss_slate")));
    assert_eq!(at(7, -40), Some(named("abyss_glassrock")));
    let cells = shaft_cells(&generator, top);
    let count = |name| {
        let block = named(name);
        cells.iter().filter(|(_, b)| *b == Some(block)).count()
    };
    assert!(count("abyss_lamp") >= 1);
    assert!(count("abyss_moth_nest") >= 1);
    assert!(count("abyss_seal") >= 2 * 100, "two discs of seal");
}

#[test]
fn two_generations_of_the_seed_make_the_same_shaft() {
    let (_tmp, paths) = game_folder();
    let top = locate_abyss(&paths);

    let first = shaft_cells(&generator(&paths), top);
    let second = shaft_cells(&generator(&paths), top);

    assert_eq!(first.len(), 15 * 15 * 51);
    assert!(first == second, "the two shafts differ");
}

#[test]
fn the_surface_above_the_shaft_is_untouched() {
    let (_tmp, paths) = game_folder();
    let top = locate_abyss(&paths);
    let modded = generator(&paths);
    let plain = WorldGenerator::new(SEED);

    let surface = block_at(&plain, top);
    assert!(surface.is_some(), "the surface block is at {top}");
    assert_eq!(block_at(&modded, top), surface);
    // nor any cell of the chunks there from the surface up
    for dx in -8..=8 {
        for dz in -8..=8 {
            for dy in 0..4 {
                let at = top + IVec3::new(dx, dy, dz);
                assert_eq!(block_at(&modded, at), block_at(&plain, at), "at {at}");
            }
        }
    }
}
