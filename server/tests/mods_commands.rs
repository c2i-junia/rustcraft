//! The commands of the mods, through a real server: a solo server on a temporary assets folder
//! that holds the content files of the game and the probe pack (`fixtures/packs/probe`), whose
//! `gameplay.wasm` answers `/probe`. Every test installs the same content (the game's and
//! `probe.ron`), so that they can share their process.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use bevy::math::IVec3;
use bevy_renet::netcode::{ClientAuthentication, NetcodeClientTransport};
use bevy_renet::RenetClient;
use server::mods::{is_time_warning, testing};
use shared::messages::{
    AuthRegisterRequest, ChatMessageRequest, ClientToServerMessage, ServerToClientMessage,
};
use shared::world::BlockId;
use shared::{
    game_message_to_payload, get_shared_renet_config, payload_to_game_message,
    ChannelResolvableExt, ContentSource, GameFolderPaths, GameServerConfig, ModSource, PROTOCOL_ID,
    STC_AUTH_CHANNEL, STC_CHUNK_DATA_CHANNEL, STC_MOB_MOTION_CHANNEL, STC_STANDARD_CHANNEL,
};

/// What a wait gives up after: a hang, never a loaded machine, is that slow (`docs/TESTING.md`).
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);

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
                chunk_cache: false,
            },
        ));
        // joined once sent the content
        client.wait_for_content();
        client
    }

    fn pump(&mut self) {
        let dt = self.last_pump.elapsed();
        self.last_pump = Instant::now();
        self.client.update(dt);
        if self.transport.update(dt, &mut self.client).is_ok() {
            for channel in [
                STC_STANDARD_CHANNEL,
                STC_MOB_MOTION_CHANNEL,
                STC_CHUNK_DATA_CHANNEL,
                STC_AUTH_CHANNEL,
            ] {
                while let Some(payload) = self.client.receive_message(channel) {
                    self.inbox.extend(
                        payload_to_game_message::<ServerToClientMessage>(&payload)
                            .unwrap()
                            .unbatched(),
                    );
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

    fn wait_for_content(&mut self) {
        self.wait_for("the content", |m| {
            matches!(m, ServerToClientMessage::Content(_)).then_some(())
        });
    }

    /// The next chat message of the server: the answers to the commands, and the notices.
    fn wait_for_chat(&mut self) -> String {
        self.wait_for("a chat message of the server", |m| match m {
            ServerToClientMessage::ChatMessage(message)
                if message.author == "Server" && !is_time_warning(&message.content) =>
            {
                Some(message.content.clone())
            }
            _ => None,
        })
    }

    /// Sends `line`, and returns the answer.
    fn ask(&mut self, line: &str) -> String {
        self.send(ClientToServerMessage::ChatMessage(ChatMessageRequest {
            content: line.to_string(),
        }));
        self.wait_for_chat()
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

/// A temporary game folder whose assets hold the content files of the game and the probe pack,
/// with its `gameplay.wasm` replaced by the probe's `wasm` when one is given.
fn game_folder(wasm: Option<&str>) -> (tempfile::TempDir, GameFolderPaths) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = GameFolderPaths {
        game_folder_path: tmp.path().to_path_buf(),
        assets_folder_path: tmp.path().join("assets"),
    };
    let content = paths.assets_folder_path.join("content");
    let base = content.join("rustcraft");
    std::fs::create_dir_all(&base).unwrap();
    let game = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/content/rustcraft");
    for entry in std::fs::read_dir(game).unwrap() {
        let path = entry.unwrap().path();
        std::fs::copy(&path, base.join(path.file_name().unwrap())).unwrap();
    }
    testing::copy_pack("probe", &content);
    if let Some(wasm) = wasm {
        std::fs::copy(
            testing::fixture("probe", wasm),
            content.join("probe").join("gameplay.wasm"),
        )
        .unwrap();
    }
    (tmp, paths)
}

/// Starts a solo server of `paths`, which reads its content files and runs its packs' mods.
fn start_server(paths: &GameFolderPaths) -> (std::net::SocketAddr, thread::JoinHandle<()>) {
    let socket =
        server::acquire_local_ephemeral_udp_socket(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
    let addr = socket.local_addr().unwrap();
    server::testing::generation_at_full_priority();
    let config = GameServerConfig {
        world_name: "probed".to_string(),
        is_solo: true,
        solo_host: None,
        saves: None,
        max_render_distance: 2,
        max_players: shared::MAX_PLAYERS,
        new_world: Default::default(),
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

#[test]
fn a_mod_command_answers_and_changes_the_world() {
    let (_tmp, paths) = game_folder(None);
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");

    let at: Vec<i32> = client
        .ask("/probe where")
        .split_whitespace()
        .map(|word| word.parse().unwrap())
        .collect();
    let at = IVec3::new(at[0], at[1], at[2]);
    // two blocks above the head, in a chunk the player is in or next to
    let cell = at + IVec3::new(0, 3, 0);
    let set = format!("/probe set {} {} {} probe_block", cell.x, cell.y, cell.z);
    assert_eq!(client.ask(&set), "ok");
    let probe_block = BlockId::from_name("probe_block").expect("the probe pack's block");
    client.wait_for("the probe block", |m| match m {
        ServerToClientMessage::BlockUpdates(updates) => updates
            .iter()
            .any(|u| u.position == cell && u.block.map(|b| b.id) == Some(probe_block))
            .then_some(()),
        _ => None,
    });
    assert_eq!(client.ask("/probe count"), "3");
    client.exit(server);
}

#[test]
fn a_pack_with_sources_and_no_wasm_is_told_to_the_operator() {
    let (_tmp, paths) = game_folder(None);
    let ghost = paths.assets_folder_path.join("content/ghost/mod");
    std::fs::create_dir_all(&ghost).unwrap();
    std::fs::write(ghost.join("Cargo.toml"), "[workspace]\n").unwrap();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");

    assert_eq!(
        client.wait_for_chat(),
        "Mod ghost is not built: run just build-mods"
    );
    // the other packs run
    assert_eq!(client.ask("/probe count"), "1");
    client.exit(server);
}

#[test]
fn a_mod_built_for_another_version_of_the_api_is_told_to_be_rebuilt() {
    let (_tmp, paths) = game_folder(Some("gameplay_old_api.wasm"));
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");

    assert_eq!(
        client.wait_for_chat(),
        "Mod probe not loaded: built for another version of the mod API: rebuild it"
    );
    assert_eq!(client.ask("/probe count"), "Unknown command: /probe count");
    client.exit(server);
}

#[test]
fn the_packs_of_a_folder_with_a_gameplay_wasm_are_loaded() {
    let tmp = tempfile::tempdir().unwrap();
    testing::copy_mod("probe", tmp.path());
    std::fs::create_dir_all(tmp.path().join("empty")).unwrap();
    let mods = server::mods::Mods::start(
        Some(Path::new(tmp.path())),
        server::mods::ModLimits::default(),
    );
    assert_eq!(mods.command_names(), ["probe", "probe-open"]);
}

/// The mods of the probe pack alone, and a world of 8 chunks with a player at (1.5, 2.2, 3.5).
fn probe_and_world() -> (server::mods::Mods, server::ServerWorldMap) {
    let dir = testing::fixture("probe", "gameplay.wasm");
    let mut mods = server::mods::Mods::start(None, Default::default());
    mods.load_pack("probe", dir.parent().unwrap()).unwrap();
    let mut world_map = server::ServerWorldMap {
        chunks: shared::world::ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::new(8, 8, 8)),
        ..Default::default()
    };
    let player = shared::players::Player::new(
        1,
        "steve".into(),
        bevy::math::Vec3::new(1.5, 2.2, 3.5),
        Default::default(),
    );
    world_map.players.insert(1, player);
    (mods, world_map)
}

#[test]
fn a_mod_reads_the_block_a_player_is_in_and_fills_boxes_from_it() {
    let (mut mods, mut world_map) = probe_and_world();
    assert_eq!(
        mods.run_command("probe where", 1, &mut world_map)
            .as_deref(),
        Some("1 2 3")
    );

    let answer = mods.run_command(
        "probe fill 2 0 0 2 1 0 stone 0 3 -1 0 3 -1 sand",
        1,
        &mut world_map,
    );

    assert_eq!(answer.as_deref(), Some("ok"));
    let block = |x, y, z| {
        world_map
            .chunks
            .get_block(IVec3::new(x, y, z))
            .map(|b| b.id)
    };
    assert_eq!(block(3, 2, 3), Some(BlockId::Stone));
    assert_eq!(block(3, 3, 3), Some(BlockId::Stone));
    assert_eq!(block(3, 4, 3), None);
    assert_eq!(block(1, 5, 2), Some(BlockId::Sand));
    assert_eq!(
        mods.run_command("castle", 1, &mut world_map),
        None,
        "a command no mod has is the game's"
    );
}
