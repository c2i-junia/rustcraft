//! The chunks a client keeps of a server's world (`AuthRegisterResponse::world_cache`): told
//! which it holds and their hashes, the server sends those unchanged since as a position only
//! (`ChunksUnchanged`), and those that changed whole; one asked again comes whole.

use bevy::math::IVec3;
use bevy_renet::netcode::{ClientAuthentication, NetcodeClientTransport};
use bevy_renet::RenetClient;
use shared::messages::{AuthRegisterRequest, ClientToServerMessage, ServerToClientMessage};
use shared::world::Chunk;
use shared::{
    game_message_to_payload, get_shared_renet_config, payload_to_game_message,
    ChannelResolvableExt, GameFolderPaths, GameServerConfig, ModSource, NewWorldSettings,
    ServerAuth, PROTOCOL_ID, STC_AUTH_CHANNEL, STC_CHUNK_DATA_CHANNEL, STC_MOB_MOTION_CHANNEL,
    STC_STANDARD_CHANNEL,
};
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

/// What a wait gives up after: a hang, never a loaded machine, is that slow (`docs/TESTING.md`).
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const PUMP_INTERVAL: Duration = Duration::from_millis(5);

/// Starts a dedicated server of a generated world in a game folder of its own, and returns the
/// folder and the address of the server. Nothing stops it: its thread lasts until the test ends.
fn start_server(world_name: &str) -> (tempfile::TempDir, SocketAddr) {
    start_server_of(world_name, 147)
}

/// `start_server`, of a world of `seed`.
fn start_server_of(world_name: &str, seed: u32) -> (tempfile::TempDir, SocketAddr) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = GameFolderPaths {
        game_folder_path: tmp.path().to_path_buf(),
        assets_folder_path: tmp.path().join("assets"),
    };
    let socket =
        server::acquire_local_ephemeral_udp_socket(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
    let addr = socket.local_addr().unwrap();
    let config = GameServerConfig {
        world_name: world_name.to_string(),
        is_solo: false,
        solo_host: None,
        saves: None,
        max_render_distance: shared::DEFAULT_MAX_RENDER_DISTANCE,
        max_players: shared::MAX_PLAYERS,
        new_world: NewWorldSettings {
            seed: Some(seed),
            ..Default::default()
        },
        auth: ServerAuth::Offline,
        content: Default::default(),
        mods: ModSource::Off,
    };
    let options = server::ServerOptions {
        network_packs: Vec::new(),
        ephemeral: true,
        telemetry: false,
        clock: Default::default(),
        bench: false,
        spawn_at_rim: None,
        park: None,
        habitants: false,
    };
    thread::spawn(move || {
        server::init_with_options(socket, None, config, paths, None, options).unwrap()
    });
    (tmp, addr)
}

struct TestClient {
    client: RenetClient,
    transport: NetcodeClientTransport,
    inbox: Vec<ServerToClientMessage>,
    last_pump: Instant,
}

impl TestClient {
    fn connect(server_addr: SocketAddr, client_id: u64) -> Self {
        let authentication = ClientAuthentication::Unsecure {
            server_addr,
            client_id,
            user_data: None,
            protocol_id: PROTOCOL_ID,
        };
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap();
        Self {
            client: RenetClient::new(get_shared_renet_config()),
            transport: NetcodeClientTransport::new(now, authentication, socket).unwrap(),
            inbox: Vec::new(),
            last_pump: Instant::now(),
        }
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
                    self.inbox.push(payload_to_game_message(&payload).unwrap());
                }
            }
            let _ = self.transport.send_packets(&mut self.client);
        }
        thread::sleep(PUMP_INTERVAL);
    }

    fn send(&mut self, message: ClientToServerMessage) {
        let channel = message.get_channel_id();
        self.client
            .send_message(channel, game_message_to_payload(message));
    }

    /// Connects and authenticates as `username`, saying whether it keeps chunks, and returns
    /// the key of the world the server gave.
    fn join(&mut self, username: &str, chunk_cache: bool) -> Option<u64> {
        let start = Instant::now();
        while !self.client.is_connected() {
            assert!(start.elapsed() < WAIT_TIMEOUT, "never connected");
            self.pump();
        }
        self.send(
            AuthRegisterRequest {
                username: username.to_string(),
                render_distance: 2,
                skin: Default::default(),
                proof: None,
                chunk_cache,
            }
            .into(),
        );
        loop {
            assert!(start.elapsed() < WAIT_TIMEOUT, "never authenticated");
            if let Some(index) = self
                .inbox
                .iter()
                .position(|m| matches!(m, ServerToClientMessage::AuthRegisterResponse(_)))
            {
                let ServerToClientMessage::AuthRegisterResponse(response) =
                    self.inbox.remove(index)
                else {
                    unreachable!()
                };
                return response.world_cache;
            }
            self.pump();
        }
    }

    /// The chunks sent whole and those said unchanged, from the first one until none came for
    /// `quiet`.
    fn chunks_until_quiet(&mut self, quiet: Duration) -> (HashMap<IVec3, Chunk>, HashSet<IVec3>) {
        let start = Instant::now();
        let mut last = Instant::now();
        let (mut whole, mut unchanged) = (HashMap::new(), HashSet::new());
        while (whole.is_empty() && unchanged.is_empty()) || last.elapsed() < quiet {
            assert!(start.elapsed() < WAIT_TIMEOUT, "the chunks never stopped");
            self.pump();
            for message in std::mem::take(&mut self.inbox) {
                match message {
                    ServerToClientMessage::WorldUpdate(update) if !update.new_map.is_empty() => {
                        whole.extend(update.new_map);
                        last = Instant::now();
                    }
                    ServerToClientMessage::ChunksUnchanged(positions) => {
                        unchanged.extend(positions);
                        last = Instant::now();
                    }
                    _ => {}
                }
            }
        }
        (whole, unchanged)
    }

    fn leave(mut self) {
        self.send(ClientToServerMessage::Exit);
        for _ in 0..5 {
            self.pump();
        }
        self.client.disconnect();
        let _ = self.transport.send_packets(&mut self.client);
    }
}

/// The chunks of varied cells of `chunks`, with their hashes.
fn varied(chunks: &HashMap<IVec3, Chunk>) -> HashMap<IVec3, u64> {
    chunks
        .iter()
        .filter(|(_, chunk)| chunk.uniform().is_none())
        .map(|(&position, chunk)| (position, chunk.content_hash()))
        .collect()
}

#[test]
fn chunks_the_client_holds_unchanged_are_sent_as_their_position() {
    let (_folder, address) = start_server("cached");
    let mut first = TestClient::connect(address, 1);
    let key = first.join("Alice", true);
    assert!(key.is_some(), "a dedicated server gives its world a key");
    first.send(ClientToServerMessage::CachedChunks(Vec::new()));
    let (received, unchanged) = first.chunks_until_quiet(Duration::from_millis(1500));
    assert!(unchanged.is_empty());
    first.leave();
    let held = varied(&received);
    assert!(
        held.len() >= 4,
        "only {} chunks of varied cells",
        held.len()
    );

    // the second visit holds them all, one of them changed since
    let mut positions: Vec<IVec3> = held.keys().copied().collect();
    positions.sort_by_key(|p| p.to_array());
    let changed = positions[0];
    let mut told: Vec<(IVec3, u64)> = held.iter().map(|(&p, &h)| (p, h)).collect();
    for (position, hash) in &mut told {
        if *position == changed {
            *hash ^= 1;
        }
    }
    let mut second = TestClient::connect(address, 2);
    assert_eq!(
        second.join("Bob", true),
        key,
        "the same world, the same key"
    );
    second.send(ClientToServerMessage::CachedChunks(told));
    let (whole, unchanged) = second.chunks_until_quiet(Duration::from_millis(1500));
    let expected: HashSet<IVec3> = positions[1..].iter().copied().collect();
    assert_eq!(unchanged, expected);
    assert!(whole.contains_key(&changed), "the changed chunk came whole");
    assert!(
        whole.keys().all(|position| !unchanged.contains(position)),
        "a chunk came both ways"
    );
    // the varied chunks came again in all, one way or the other
    let mut again = varied(&whole).into_keys().collect::<HashSet<_>>();
    again.extend(&unchanged);
    assert!(held.keys().all(|position| again.contains(position)));

    // one asked again, which the client could not read back, comes whole
    let asked = positions[1];
    second.send(ClientToServerMessage::ResendChunks(vec![asked]));
    let (whole, _) = second.chunks_until_quiet(Duration::from_millis(1000));
    assert_eq!(
        whole.get(&asked).map(Chunk::content_hash),
        Some(held[&asked])
    );
    second.leave();
}

#[test]
fn a_client_that_never_says_what_it_holds_gets_its_chunks_all_the_same() {
    let (_folder, address) = start_server("silent");
    let mut client = TestClient::connect(address, 1);
    assert!(client.join("Alice", true).is_some());
    // no `CachedChunks`: the server waits a moment only
    let (whole, unchanged) = client.chunks_until_quiet(Duration::from_millis(2500));
    assert!(!varied(&whole).is_empty());
    assert!(unchanged.is_empty());
    client.leave();
}

/// An ephemeral world, as the lobby of the network, keeps its key when it starts again with
/// another seed: the chunks unchanged are used again, the others sent.
#[test]
fn an_ephemeral_world_started_again_with_another_seed_keeps_its_key() {
    let keys: Vec<Option<u64>> = [147, 148]
        .into_iter()
        .map(|seed| {
            let (_folder, address) = start_server_of("lobby", seed);
            let mut client = TestClient::connect(address, 1);
            let key = client.join("Alice", true);
            client.leave();
            key
        })
        .collect();
    assert!(keys[0].is_some());
    assert_eq!(keys[0], keys[1]);
}
