//! End-to-end test of a solo session: a real server thread driven over loopback UDP by a
//! renet client set up the same way as `client/src/network/setup.rs`.

use bevy::math::{IVec3, Vec3};
use bevy::prelude::Transform;
use bevy_renet::netcode::{ClientAuthentication, NetcodeClientTransport};
use bevy_renet::RenetClient;
use ed25519_dalek::SigningKey;
use rustcraft_protocol::api::{AccountSummary, MemberRole, Profile, RealmConfig, RealmMember};
use rustcraft_protocol::identity::{
    player_id, sign, sign_join, Certificate, CERTIFICATE_LIFETIME_SECS, CERTIFICATE_VERSION,
};
use server::hub::{RealmEvent, RealmLink, RealmWatch};
use server::{read_chunk, region_file_name, region_of, write_chunk_in_region};
use shared::commands::COMMANDS;
use shared::messages::{
    AuthRegisterRequest, ChatMessageRequest, ClientToServerMessage, FigureHolds, FullChatMessage,
    GameNightStage, JoinProof, LangText, NetworkAction, PartyPanelMember, PartyPanelPlace,
    PlayerFrameInput, PlayerId, RecordView, RivalView, SceneryChange, ServerToClientMessage,
};
use shared::players::armour::{ArmourPiece, WornArmour};
use shared::players::blocks::HIT_MS;
use shared::players::game_mode::GameMode;
use shared::players::inventory::InventoryAction;
use shared::players::progress::Achievement;
use shared::players::skin::{PlayerSkin, SKIN_BYTES};
use shared::players::{Inventory, Player};
use shared::status::{StatusReply, StatusRequest};
use shared::world::{
    chunk_distance, global_block_to_chunk_pos, grid_slot, lair, raycast, to_local_pos,
    world_position_to_chunk_position, BlockData, BlockDirection, BlockId, ChunkMap, Enchantment,
    FaceDirection, FaceDirectionExt, ItemId, ItemStack, ItemType, MobId, MobKind, Portal,
    PortalColor, ServerMob, TerrainNoises, WeatherKind, BREAK_PROGRESS_FULL,
};
use shared::{
    game_message_to_payload, get_shared_renet_config, payload_to_game_message,
    ChannelResolvableExt, GameFolderPaths, GameServerConfig, HubTrust, ModSource, ServerAuth,
    DAY_DURATION_IN_TICKS, MAX_INVENTORY_SLOTS, MIDNIGHT_IN_DAY, NOON_IN_DAY, PROTOCOL_HASH,
    PROTOCOL_ID,
};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};
use uuid::Uuid;

/// What a wait gives up after: a hang, never a loaded machine, is that slow
/// (`docs/how-to/run-the-tests.md`, "A loaded machine").
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const PUMP_INTERVAL: Duration = Duration::from_millis(5);
const PLAYER_ID: u64 = 42;
const WORLD_NAME: &str = "session-test";
/// A seed whose terrain is bare and level around the spawn column: a snow plain, at y = 67.
const FLAT_SPAWN_SEED: u32 = 147;

struct TestServer {
    tmp: tempfile::TempDir,
    addr: std::net::SocketAddr,
    /// Where the server answers status requests, when it does.
    status_addr: Option<std::net::SocketAddr>,
    handle: Option<JoinHandle<()>>,
}

impl TestServer {
    /// Starts a solo server on an ephemeral loopback port, saving into a temporary folder.
    fn start(world_name: &str) -> Self {
        Self::start_in(tempfile::tempdir().unwrap(), world_name)
    }

    /// Same, saving into `tmp`, which may already hold the saves of an earlier server.
    fn start_in(tmp: tempfile::TempDir, world_name: &str) -> Self {
        Self::start_with(tmp, world_name, true)
    }

    /// Starts a server like the `server` binary does: it serves several players and outlives
    /// their `Exit`. Nothing stops it, so its thread lasts until the test process ends.
    fn start_dedicated(world_name: &str) -> Self {
        Self::start_with(tempfile::tempdir().unwrap(), world_name, false)
    }

    /// A dedicated server whose game folder holds `ops`, the RON list of its operators.
    fn start_dedicated_with_ops(world_name: &str, ops: &str) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join(server::OPS_FILE), ops).unwrap();
        Self::start_with(tmp, world_name, false)
    }

    /// Same, and it answers status requests on the port next to its game port.
    fn start_dedicated_with_status(world_name: &str) -> Self {
        let (socket, status) =
            server::acquire_local_socket_pair(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
        Self::start_on(
            tempfile::tempdir().unwrap(),
            world_name,
            false,
            socket,
            Some(status),
            shared::MAX_PLAYERS,
            ServerAuth::Offline,
            None,
        )
    }

    /// A dedicated server that holds at most `max_players` players.
    fn start_dedicated_with_max_players(world_name: &str, max_players: usize) -> Self {
        let socket =
            server::acquire_local_ephemeral_udp_socket(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
        Self::start_on(
            tempfile::tempdir().unwrap(),
            world_name,
            false,
            socket,
            None,
            max_players,
            ServerAuth::Offline,
            None,
        )
    }

    fn start_with(tmp: tempfile::TempDir, world_name: &str, is_solo: bool) -> Self {
        let socket =
            server::acquire_local_ephemeral_udp_socket(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
        Self::start_on(
            tmp,
            world_name,
            is_solo,
            socket,
            None,
            shared::MAX_PLAYERS,
            ServerAuth::Offline,
            None,
        )
    }

    /// A dedicated server whose players join with the accounts of the hub `trust` describes.
    fn start_hub(world_name: &str, trust: HubTrust) -> Self {
        Self::start_hub_in(tempfile::tempdir().unwrap(), world_name, trust)
    }

    /// Same, in the game folder `tmp`, which may hold its lists and the saves of a server.
    fn start_hub_in(tmp: tempfile::TempDir, world_name: &str, trust: HubTrust) -> Self {
        server::set_profile_lookup(hub_profile);
        let socket =
            server::acquire_local_ephemeral_udp_socket(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
        Self::start_on(
            tmp,
            world_name,
            false,
            socket,
            None,
            shared::MAX_PLAYERS,
            ServerAuth::Hub(trust),
            None,
        )
    }

    /// A hosted world of the hub `trust` describes, with the members of `initial`: the events
    /// the hub would send are those of the sender.
    fn start_hosted(
        trust: HubTrust,
        initial: RealmConfig,
    ) -> (Self, std::sync::mpsc::Sender<RealmEvent>) {
        // a hub that refuses every call: the reports are not sent
        Self::start_hosted_in(
            tempfile::tempdir().unwrap(),
            trust,
            initial,
            "http://127.0.0.1:9",
        )
    }

    /// `start_hosted`, in the game folder `tmp`, whose realm calls the hub at `url`.
    fn start_hosted_in(
        tmp: tempfile::TempDir,
        trust: HubTrust,
        initial: RealmConfig,
        url: &str,
    ) -> (Self, std::sync::mpsc::Sender<RealmEvent>) {
        server::set_profile_lookup(hub_profile);
        let socket =
            server::acquire_local_ephemeral_udp_socket(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
        let (sender, events) = std::sync::mpsc::channel();
        let server = Self::start_on(
            tmp,
            WORLD_NAME,
            false,
            socket,
            None,
            shared::MAX_PLAYERS,
            ServerAuth::Hub(trust),
            Some(RealmWatch {
                initial,
                events,
                link: RealmLink::new(url, Uuid::nil(), "token".into()),
            }),
        );
        (server, sender)
    }

    fn start_on(
        tmp: tempfile::TempDir,
        world_name: &str,
        is_solo: bool,
        socket: UdpSocket,
        status: Option<UdpSocket>,
        max_players: usize,
        auth: ServerAuth,
        realm: Option<RealmWatch>,
    ) -> Self {
        // A new world gets a fixed seed: a random one may put a tree or the sea at the spawn
        let world_dir = tmp.path().join("saves").join(world_name);
        if !world_dir.join("world.ron").exists() {
            std::fs::create_dir_all(&world_dir).unwrap();
            std::fs::write(
                world_dir.join("world.ron"),
                format!(
                    r#"(format_version: 2, name: "{world_name}", seed: ({FLAT_SPAWN_SEED}), time: 0, mobs: {{}})"#
                ),
            )
            .unwrap();
        }
        let paths = GameFolderPaths {
            game_folder_path: tmp.path().to_path_buf(),
            assets_folder_path: tmp.path().join("assets"),
        };
        let addr = socket.local_addr().unwrap();
        let status_addr = status.as_ref().map(|status| status.local_addr().unwrap());
        // The first server of the process makes the generation pool, solo or not
        server::testing::generation_at_full_priority();
        let config = GameServerConfig {
            world_name: world_name.to_string(),
            is_solo,
            solo_host: None,
            saves: None,
            max_render_distance: shared::DEFAULT_MAX_RENDER_DISTANCE,
            max_players,
            new_world: Default::default(),
            auth,
            content: Default::default(),
            // the tests that put a mod in their assets (`with_probe`) run it
            mods: if paths.assets_folder_path.join("content").is_dir() {
                ModSource::Packs
            } else {
                ModSource::Off
            },
        };
        let handle = thread::spawn(move || match (realm, status) {
            (Some(realm), status) => {
                server::init_hosted(socket, status, config, paths, realm).unwrap()
            }
            (None, Some(status)) => {
                server::init_with_status(socket, status, config, paths).unwrap()
            }
            (None, None) => server::init(socket, config, paths).unwrap(),
        });
        Self {
            tmp,
            addr,
            status_addr,
            handle: Some(handle),
        }
    }

    fn world_dir(&self) -> std::path::PathBuf {
        self.tmp.path().join("saves").join(WORLD_NAME)
    }

    /// The names of the files in `chunks/` of the world, sorted.
    fn chunk_files(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(self.world_dir().join("chunks")) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// Waits for the server thread to stop after an `Exit` message.
    fn join_after_exit(&mut self) {
        let handle = self.handle.take().expect("server already joined");
        let start = Instant::now();
        while !handle.is_finished() {
            assert!(
                start.elapsed() < WAIT_TIMEOUT,
                "server thread did not stop within {WAIT_TIMEOUT:?} after Exit"
            );
            thread::sleep(PUMP_INTERVAL);
        }
        handle.join().expect("server thread panicked");
    }
}

struct TestClient {
    id: u64,
    client: RenetClient,
    transport: NetcodeClientTransport,
    inbox: Vec<ServerToClientMessage>,
    players: server::testing::PlayerViews,
    mob_batches: shared::messages::mob::MobUnbatcher,
    /// The blocks this client knows, built like the game client does: from the chunks it
    /// receives and the block updates applied on top.
    world: ChunkMap,
    /// Every chunk received, in order, one entry per time it was sent.
    chunk_arrivals: Vec<IVec3>,
    last_pump: Instant,
}

impl TestClient {
    fn connect(server_addr: std::net::SocketAddr, client_id: u64) -> Self {
        let authentication = ClientAuthentication::Unsecure {
            server_addr,
            client_id,
            user_data: None,
            protocol_id: PROTOCOL_HASH,
        };
        Self::connect_with(authentication, client_id)
    }

    /// Connects with the netcode connect token `token` (in bytes), as the client of a session
    /// of the official network does.
    fn connect_with_token(token: &[u8]) -> Self {
        let connect_token = bevy_renet::netcode::ConnectToken::read(&mut &token[..]).unwrap();
        let client_id = connect_token.client_id;
        Self::connect_with(ClientAuthentication::Secure { connect_token }, client_id)
    }

    fn connect_with(authentication: ClientAuthentication, client_id: u64) -> Self {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap();
        Self {
            id: client_id,
            client: RenetClient::new(get_shared_renet_config()),
            transport: NetcodeClientTransport::new(now, authentication, socket).unwrap(),
            inbox: Vec::new(),
            players: server::testing::PlayerViews::new(client_id),
            mob_batches: Default::default(),
            world: ChunkMap::default(),
            chunk_arrivals: Vec::new(),
            last_pump: Instant::now(),
        }
    }

    /// Advances renet once and moves every received message into the inbox. Does nothing
    /// more than sleep once the server has disconnected us: check `client.is_disconnected()`.
    fn pump(&mut self) {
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
            // Fails only when the server disconnected us, which `update` reports next time.
            let _ = self.transport.send_packets(&mut self.client);
        }
        thread::sleep(PUMP_INTERVAL);
    }

    fn apply_to_world(&mut self, message: &ServerToClientMessage) {
        match message {
            ServerToClientMessage::WorldUpdate(update) => {
                for (pos, chunk) in &update.new_map {
                    self.world.insert_chunk(*pos, chunk.clone());
                    self.chunk_arrivals.push(*pos);
                }
            }
            ServerToClientMessage::ChunkUnloads(chunks) => {
                for pos in chunks {
                    self.world.remove_chunk(*pos);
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
            ServerToClientMessage::BlockCracks(cracks) => {
                for crack in cracks {
                    self.world
                        .set_crack(crack.position, crack.progress, crack.miner);
                }
            }
            _ => {}
        }
    }

    /// The cracks of `position` received and not yet taken from the inbox, with their miners.
    fn take_cracks_for(&mut self, position: IVec3) -> Vec<(u8, Option<PlayerId>)> {
        let mut cracks = Vec::new();
        self.inbox.retain(|message| {
            let ServerToClientMessage::BlockCracks(batch) = message else {
                return true;
            };
            cracks.extend(
                batch
                    .iter()
                    .filter(|crack| crack.position == position)
                    .map(|crack| (crack.progress, crack.miner)),
            );
            false
        });
        cracks
    }

    /// What `position` became in the messages received and not yet taken from the inbox: its
    /// cracks and its block, in their order.
    fn take_news_of(&mut self, position: IVec3) -> Vec<CellNews> {
        let mut news = Vec::new();
        self.inbox.retain(|message| {
            match message {
                ServerToClientMessage::BlockCracks(batch) => news.extend(
                    batch
                        .iter()
                        .filter(|crack| crack.position == position)
                        .map(|crack| CellNews::Crack(crack.progress, crack.miner)),
                ),
                ServerToClientMessage::BlockUpdates(batch) => news.extend(
                    batch
                        .updates
                        .iter()
                        .filter(|u| u.position == position)
                        .map(|u| CellNews::Block(u.block)),
                ),
                _ => return true,
            }
            false
        });
        news
    }

    /// The block updates for `position` received and not yet taken from the inbox.
    fn take_updates_for(&mut self, position: IVec3) -> Vec<Option<BlockData>> {
        let mut updates = Vec::new();
        self.inbox.retain(|message| {
            let ServerToClientMessage::BlockUpdates(batch) = message else {
                return true;
            };
            updates.extend(
                batch
                    .updates
                    .iter()
                    .filter(|u| u.position == position)
                    .map(|u| u.block),
            );
            false
        });
        updates
    }

    /// Flushes queued messages without reading, for the last message before a shutdown.
    fn send_packets(&mut self) {
        self.transport.send_packets(&mut self.client).unwrap();
    }

    /// Pumps until the netcode handshake is done. Fails the test after `WAIT_TIMEOUT`.
    fn wait_connected(&mut self) {
        let start = Instant::now();
        while !self.client.is_connected() {
            assert!(
                start.elapsed() < WAIT_TIMEOUT,
                "client did not connect within {WAIT_TIMEOUT:?}"
            );
            self.pump();
        }
    }

    fn send(&mut self, message: ClientToServerMessage) {
        let channel = message.get_channel_id();
        self.client
            .send_message(channel, game_message_to_payload(message));
    }

    /// Pumps until a view of a player accepted by `pick` is told (`PlayerViews`), takes it from
    /// the queue and returns what `pick` extracted. Fails the test after `WAIT_TIMEOUT`.
    fn wait_for_player<T>(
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

    /// Pumps until a message accepted by `pick` arrives, removes it from the inbox and
    /// returns what `pick` extracted. Fails the test after `WAIT_TIMEOUT`.
    fn wait_for<T>(
        &mut self,
        what: &str,
        mut pick: impl FnMut(&ServerToClientMessage) -> Option<T>,
    ) -> T {
        let start = Instant::now();
        loop {
            if let Some(index) = self.inbox.iter().position(|m| pick(m).is_some()) {
                let message = self.inbox.remove(index);
                return pick(&message).unwrap();
            }
            assert!(
                start.elapsed() < WAIT_TIMEOUT,
                "timed out after {WAIT_TIMEOUT:?} waiting for {what}"
            );
            self.pump();
        }
    }
}

#[test]
fn a_server_with_two_places_refuses_a_third_client() {
    let server = TestServer::start_dedicated_with_max_players(WORLD_NAME, 2);
    let mut clients: Vec<TestClient> = (1..=2)
        .map(|id| TestClient::connect(server.addr, id))
        .collect();
    for client in &mut clients {
        client.wait_connected();
    }

    let mut third = TestClient::connect(server.addr, 3);
    let start = Instant::now();
    while !third.client.is_disconnected() {
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "the third client was neither accepted nor refused"
        );
        assert!(!third.client.is_connected(), "the third client got in");
        third.pump();
    }
    // the two first are still there
    for client in &mut clients {
        client.pump();
        assert!(client.client.is_connected());
    }
}

#[test]
fn solo_session_from_auth_to_exit() {
    let mut server = TestServer::start(WORLD_NAME);
    let mut client = TestClient::connect(server.addr, PLAYER_ID);

    let id = client.id;

    // 1. Authentication
    client.wait_connected();
    client.send(
        AuthRegisterRequest {
            username: "tester".to_string(),
            render_distance: 2,
            skin: Default::default(),
            proof: None,
            chunk_cache: false,
        }
        .into(),
    );
    let auth = client.wait_for("AuthRegisterResponse", |m| match m {
        ServerToClientMessage::AuthRegisterResponse(r) => Some(r.clone()),
        _ => None,
    });
    assert_eq!(auth.username, "tester");
    assert_eq!(auth.session_token, client.id);
    assert_eq!(auth.seed, FLAT_SPAWN_SEED);

    // 2. World chunks and our own spawn
    let chunk_count = client.wait_for("WorldUpdate with chunks", |m| match m {
        ServerToClientMessage::WorldUpdate(u) if !u.new_map.is_empty() => Some(u.new_map.len()),
        _ => None,
    });
    assert!(chunk_count > 0);
    let spawn = client.wait_for("PlayerSpawn for our id", |m| match m {
        ServerToClientMessage::PlayerSpawn(s) if s.id == id => Some(s.clone()),
        _ => None,
    });
    assert_eq!(spawn.name, "tester");

    // 3. Inputs are acknowledged
    let input = PlayerFrameInput {
        time_ms: 1234,
        delta_ms: 16,
        ..Default::default()
    };
    client.send(ClientToServerMessage::PlayerInputs(vec![input]));
    let update = client.wait_for_player("PlayerUpdate acknowledging the input", |m| match m {
        u if u.id == id && u.last_ack_time == 1234 => Some(u.clone()),
        _ => None,
    });
    assert_eq!(update.last_ack_time, 1234);

    // 4. Save: the files must exist before we ask the server to exit. The chunk files are
    // written aside, `.tmp`, then all put in place at once
    client.send(ClientToServerMessage::SaveWorldRequest);
    client.send_packets();
    let world_dir = server.world_dir();
    let player_file = world_dir.join("players").join(format!("{}.ron", client.id));
    let start = Instant::now();
    while !(world_dir.join("world.ron").is_file()
        && player_file.is_file()
        && server
            .chunk_files()
            .iter()
            .any(|name| name.ends_with(".region")))
    {
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "world.ron, the chunk files and the player file were not saved within {WAIT_TIMEOUT:?}"
        );
        client.pump();
    }
    // 5. Exit
    client.send(ClientToServerMessage::Exit);
    // Only send: the server disconnects us as it shuts down.
    client.send_packets();
    server.join_after_exit();
}

fn auth_request(username: &str) -> ClientToServerMessage {
    AuthRegisterRequest {
        username: username.to_string(),
        render_distance: 2,
        skin: Default::default(),
        proof: None,
        chunk_cache: false,
    }
    .into()
}

fn inputs_at(time_ms: u64) -> ClientToServerMessage {
    ClientToServerMessage::PlayerInputs(vec![PlayerFrameInput {
        time_ms,
        delta_ms: 16,
        ..Default::default()
    }])
}

#[test]
fn messages_before_authentication_are_ignored() {
    let mut server = TestServer::start(WORLD_NAME);
    let mut client = TestClient::connect(server.addr, PLAYER_ID + 1);
    let id = client.id;
    client.wait_connected();

    // Neither of these may crash the server, nor be acted upon.
    client.send(ClientToServerMessage::ChatMessage(ChatMessageRequest {
        content: "hello before auth".to_string(),
    }));
    client.send(inputs_at(999));
    client.send(auth_request("late"));
    let auth = client.wait_for("AuthRegisterResponse", |m| match m {
        ServerToClientMessage::AuthRegisterResponse(r) => Some(r.clone()),
        _ => None,
    });
    assert_eq!(auth.username, "late");

    // The server is alive and handles inputs sent after authenticating.
    client.send(inputs_at(2000));
    client.wait_for_player("PlayerUpdate acknowledging the input", |m| match m {
        u if u.id == id && u.last_ack_time == 2000 => Some(()),
        _ => None,
    });
    assert!(
        !client
            .players
            .queued()
            .iter()
            .any(|u| u.last_ack_time == 999),
        "the input sent before authentication was processed"
    );

    client.send(ClientToServerMessage::Exit);
    client.send_packets();
    server.join_after_exit();
}

#[test]
fn solo_server_stops_on_exit_from_a_client_that_never_authenticated() {
    let mut server = TestServer::start(WORLD_NAME);
    let mut client = TestClient::connect(server.addr, PLAYER_ID + 2);
    client.wait_connected();

    client.send(ClientToServerMessage::Exit);
    client.send_packets();
    server.join_after_exit();
}

#[test]
fn duplicate_username_is_disconnected_without_blocking_others() {
    let mut server = TestServer::start(WORLD_NAME);
    let mut first = TestClient::connect(server.addr, PLAYER_ID);
    let first_id = first.id;
    authenticate(&mut first, "same");

    let mut second = TestClient::connect(server.addr, PLAYER_ID + 1);
    second.wait_connected();
    second.send(auth_request("same"));
    let start = Instant::now();
    while !second.client.is_disconnected() {
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "duplicate client was not disconnected within {WAIT_TIMEOUT:?}"
        );
        second.pump();
    }

    // The first client is still served.
    first.send(inputs_at(77));
    first.wait_for_player("PlayerUpdate acknowledging the input", |m| match m {
        u if u.id == first_id && u.last_ack_time == 77 => Some(()),
        _ => None,
    });

    first.send(ClientToServerMessage::Exit);
    first.send_packets();
    server.join_after_exit();
}

#[test]
fn invalid_usernames_are_refused_and_valid_ones_are_trimmed() {
    let mut server = TestServer::start(WORLD_NAME);
    let refused = [
        String::new(),
        "   \t ".to_string(),
        "x".repeat(33),
        "bad\nname".to_string(),
        "nul\0".to_string(),
    ];
    for (n, name) in refused.iter().enumerate() {
        let mut client = TestClient::connect(server.addr, PLAYER_ID + 10 + n as u64);
        client.wait_connected();
        client.send(auth_request(name));
        let start = Instant::now();
        while !client.client.is_disconnected() {
            assert!(
                start.elapsed() < WAIT_TIMEOUT,
                "the name {name:?} was not refused within {WAIT_TIMEOUT:?}"
            );
            client.pump();
        }
        assert!(
            !client
                .inbox
                .iter()
                .any(|m| matches!(m, ServerToClientMessage::AuthRegisterResponse(_))),
            "the name {name:?} was answered"
        );
    }

    // The longest name is accepted, and the stored name has no surrounding spaces
    let mut long = TestClient::connect(server.addr, PLAYER_ID);
    authenticate(&mut long, &"y".repeat(32));
    let mut padded = TestClient::connect(server.addr, PLAYER_ID + 1);
    padded.wait_connected();
    padded.send(auth_request("  Verif \t"));
    let auth = padded.wait_for("AuthRegisterResponse", |m| match m {
        ServerToClientMessage::AuthRegisterResponse(r) => Some(r.clone()),
        _ => None,
    });
    assert_eq!(auth.username, "Verif");

    long.send(ClientToServerMessage::Exit);
    long.send_packets();
    server.join_after_exit();
}

/// A client that sends a burst of inputs at once (a speed hack, or a stall of its network) gains
/// no speed: the server takes one input of it a real-time tick, and skips the oldest of those
/// waiting past `MAX_BUFFERED_INPUTS`, never simulated, so that the burst does not hold its
/// player behind for long either.
#[test]
fn a_burst_of_inputs_is_taken_one_a_tick_and_its_oldest_are_skipped() {
    let mut server = TestServer::start(WORLD_NAME);
    let mut client = TestClient::connect(server.addr, PLAYER_ID);
    let id = client.id;
    authenticate(&mut client, "flooder");

    let burst = 60;
    let frames: Vec<_> = (1..=burst)
        .map(|seq| PlayerFrameInput {
            seq,
            time_ms: u64::from(seq) * 16,
            delta_ms: 16,
            ..Default::default()
        })
        .collect();
    client.send(ClientToServerMessage::PlayerInputs(frames));
    let mut acked = std::collections::BTreeSet::new();
    client.wait_for_player("the acknowledgement of the burst's last input", |view| {
        if view.id == id && view.last_ack_seq > 0 {
            acked.insert(view.last_ack_seq);
        }
        (view.id == id && view.last_ack_seq == burst).then_some(())
    });
    let kept = server::testing::MAX_BUFFERED_INPUTS as u32;
    assert!(
        acked.iter().all(|&seq| seq > burst - kept),
        "an input skipped was simulated: {acked:?}"
    );
    // A later input is simulated
    client.send(ClientToServerMessage::PlayerInputs(vec![
        PlayerFrameInput {
            seq: burst + 1,
            time_ms: 100_000,
            delta_ms: 16,
            ..Default::default()
        },
    ]));
    client.wait_for_player("the acknowledgement of the later input", |view| {
        (view.id == id && view.last_ack_seq == burst + 1).then_some(())
    });

    client.send(ClientToServerMessage::Exit);
    client.send_packets();
    server.join_after_exit();
}

#[test]
fn a_second_authentication_request_changes_nothing() {
    let mut server = TestServer::start(WORLD_NAME);
    let mut client = TestClient::connect(server.addr, PLAYER_ID);
    let id = client.id;
    authenticate(&mut client, "orig");

    client.send(auth_request("renamed"));
    client.send(inputs_at(5));
    client.wait_for_player("PlayerUpdate acknowledging the input", |m| match m {
        u if u.id == id && u.last_ack_time == 5 => Some(()),
        _ => None,
    });

    // No second answer, and a newcomer sees the original name only
    let mut newcomer = TestClient::connect(server.addr, PLAYER_ID + 1);
    newcomer.wait_connected();
    newcomer.send(auth_request("newcomer"));
    let auth = newcomer.wait_for("AuthRegisterResponse", |m| match m {
        ServerToClientMessage::AuthRegisterResponse(r) => Some(r.clone()),
        _ => None,
    });
    let names: Vec<_> = auth.players.iter().map(|p| p.name.as_str()).collect();
    assert!(names.contains(&"orig"), "{names:?}");
    assert!(!names.contains(&"renamed"), "{names:?}");
    assert!(
        !client
            .inbox
            .iter()
            .any(|m| matches!(m, ServerToClientMessage::AuthRegisterResponse(_))),
        "the client was answered a second time"
    );
    // The name "renamed" is still free: the request did not register it
    let mut other = TestClient::connect(server.addr, PLAYER_ID + 2);
    authenticate(&mut other, "renamed");

    client.send(ClientToServerMessage::Exit);
    client.send_packets();
    server.join_after_exit();
}

/// Flies the player forward and up, then returns the position the server acknowledged.
fn fly_away(client: &mut TestClient, first_time_ms: u64) -> Vec3 {
    set_game_mode(client, "creative");
    let frame = |time_ms, actions: &[NetworkAction]| PlayerFrameInput {
        time_ms,
        delta_ms: 100,
        inputs: actions.iter().cloned().collect(),
        ..Default::default()
    };
    let last_time_ms = first_time_ms + 5;
    let mut frames = vec![frame(first_time_ms, &[NetworkAction::ToggleFlyMode])];
    for time_ms in first_time_ms + 1..=last_time_ms {
        frames.push(frame(
            time_ms,
            &[NetworkAction::MoveForward, NetworkAction::JumpOrFlyUp],
        ));
    }
    client.send(ClientToServerMessage::PlayerInputs(frames));

    let id = client.id;
    client.wait_for_player(
        "PlayerUpdate acknowledging the last flight input",
        |m| match m {
            u if u.id == id && u.last_ack_time == last_time_ms => Some(u.movement.position),
            _ => None,
        },
    )
}

/// Runs `/gamemode <mode>` and waits for its answer, so that the inputs sent next are
/// simulated in that mode.
fn set_game_mode(client: &mut TestClient, mode: &str) {
    client.send(chat_message(&format!("/gamemode {mode}")));
    let expected = format!("Game mode set to {mode}");
    client.wait_for("the answer to /gamemode", |m| match m {
        ServerToClientMessage::ChatMessage(message) if message.content == expected => Some(()),
        _ => None,
    });
}

/// Walks the player a few blocks to its right, out of the way of another player who spawned on
/// the same spot: a left click whose ray starts inside another player strikes that player
/// (`combat::interact`) instead of reaching the block or the wall it aims at.
fn step_aside(client: &mut TestClient) {
    let right: &[NetworkAction] = &[NetworkAction::MoveRight];
    play(client, 1, &[right; 10]);
}

/// Sends one input of 100 ms per action set of `frames`, from `first_time_ms` on, and returns
/// the update that acknowledges the last one.
fn play(
    client: &mut TestClient,
    first_time_ms: u64,
    frames: &[&[NetworkAction]],
) -> server::testing::PlayerView {
    let inputs: Vec<PlayerFrameInput> = frames
        .iter()
        .zip(first_time_ms..)
        .map(|(actions, time_ms)| PlayerFrameInput {
            time_ms,
            delta_ms: 100,
            inputs: actions.iter().cloned().collect(),
            ..Default::default()
        })
        .collect();
    let last_time_ms = first_time_ms + frames.len() as u64 - 1;
    client.send(ClientToServerMessage::PlayerInputs(inputs));
    let id = client.id;
    client.wait_for_player("PlayerUpdate acknowledging the last input", |m| match m {
        u if u.id == id && u.last_ack_time == last_time_ms => Some(u.clone()),
        _ => None,
    })
}

fn authenticate(client: &mut TestClient, username: &str) {
    client.wait_connected();
    client.send(auth_request(username));
    client.wait_for("AuthRegisterResponse", |m| match m {
        ServerToClientMessage::AuthRegisterResponse(_) => Some(()),
        _ => None,
    });
}

#[test]
fn player_is_saved_when_it_disconnects_without_exit() {
    let mut server = TestServer::start(WORLD_NAME);
    let mut leaver = TestClient::connect(server.addr, PLAYER_ID);
    authenticate(&mut leaver, "leaver");
    let position = fly_away(&mut leaver, 1);

    // The connection just goes away: no `Exit` message.
    leaver.transport.disconnect();

    let player_file = server
        .world_dir()
        .join("players")
        .join(format!("{}.ron", PLAYER_ID));
    let start = Instant::now();
    while !player_file.is_file() {
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "player file not written within {WAIT_TIMEOUT:?} of the disconnection"
        );
        thread::sleep(PUMP_INTERVAL);
    }
    let saved: Player = ron::de::from_str(&std::fs::read_to_string(&player_file).unwrap()).unwrap();
    assert_eq!(saved.position, position);

    // Another client stops the solo server.
    let mut closer = TestClient::connect(server.addr, PLAYER_ID + 1);
    authenticate(&mut closer, "closer");
    closer.send(ClientToServerMessage::Exit);
    closer.send_packets();
    server.join_after_exit();
}

#[test]
fn reconnecting_player_gets_back_its_saved_state() {
    let mut first = TestServer::start(WORLD_NAME);
    let mut client = TestClient::connect(first.addr, PLAYER_ID);
    authenticate(&mut client, "returning");
    let position = fly_away(&mut client, 1);
    assert_ne!(position, Vec3::new(0., 80., 0.), "the player did not move");

    client.send(ClientToServerMessage::Exit);
    client.send_packets();
    first.join_after_exit();

    let second = TestServer::start_in(first.tmp, WORLD_NAME);
    let mut client = TestClient::connect(second.addr, PLAYER_ID);
    client.wait_connected();
    client.send(auth_request("returning"));
    let id = client.id;
    let spawn = client.wait_for("PlayerSpawn for our id", |m| match m {
        ServerToClientMessage::PlayerSpawn(s) if s.id == id => Some(s.clone()),
        _ => None,
    });
    assert_eq!(spawn.data.position, position);
    assert!(spawn.data.is_flying);

    let mut second = second;
    client.send(ClientToServerMessage::Exit);
    client.send_packets();
    second.join_after_exit();
}

#[test]
fn corrupt_world_file_stops_the_server_without_touching_it() {
    let tmp = tempfile::tempdir().unwrap();
    let world_dir = tmp.path().join("saves").join(WORLD_NAME);
    std::fs::create_dir_all(&world_dir).unwrap();
    let world_file = world_dir.join("world.ron");
    std::fs::write(&world_file, "not a world").unwrap();

    let paths = GameFolderPaths {
        game_folder_path: tmp.path().to_path_buf(),
        assets_folder_path: tmp.path().join("assets"),
    };
    let socket =
        server::acquire_local_ephemeral_udp_socket(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
    server::testing::generation_at_full_priority();
    let config = GameServerConfig {
        world_name: WORLD_NAME.to_string(),
        is_solo: true,
        solo_host: None,
        saves: None,
        max_render_distance: shared::DEFAULT_MAX_RENDER_DISTANCE,
        max_players: shared::MAX_PLAYERS,
        new_world: Default::default(),
        auth: Default::default(),
        content: Default::default(),
        mods: Default::default(),
    };

    let err = server::init(socket, config, paths).unwrap_err();

    // only the cause: the caller names the world
    assert!(
        err.starts_with(&format!("{}: ", world_file.display())),
        "error does not start with the file: {err}"
    );
    assert_eq!(std::fs::read_to_string(world_file).unwrap(), "not a world");
}

#[test]
fn the_chunks_follow_the_render_distance_the_player_asks_for() {
    let server = TestServer::start(WORLD_NAME);
    let mut client = TestClient::connect(server.addr, PLAYER_ID);
    client.wait_connected();
    client.send(
        AuthRegisterRequest {
            username: "viewer".to_string(),
            render_distance: 1,
            skin: Default::default(),
            proof: None,
            chunk_cache: false,
        }
        .into(),
    );
    let id = client.id;
    let spawn = client.wait_for("PlayerSpawn for our id", |m| match m {
        ServerToClientMessage::PlayerSpawn(s) if s.id == id => Some(s.data.position),
        _ => None,
    });
    let center = world_position_to_chunk_position(spawn);
    // Pumps until the client holds `count` chunks, and returns the farthest one's distance. The
    // 343 chunks at 3 are made and paced to the client in seconds, minutes on a machine busy
    // with other test runs: this fails only once no chunk came for a whole wait.
    let hold = |client: &mut TestClient, count: usize| {
        let mut start = Instant::now();
        let mut held = client.world.chunk_positions().count();
        while held != count {
            assert!(
                start.elapsed() < WAIT_TIMEOUT,
                "the client holds {held} chunks, not {count}"
            );
            client.pump();
            let now = client.world.chunk_positions().count();
            if now != held {
                held = now;
                start = Instant::now();
            }
        }
        client
            .world
            .chunk_positions()
            .map(|chunk| chunk_distance(chunk, center))
            .max()
    };

    assert_eq!(hold(&mut client, 27), Some(1));
    // a few more ticks bring nothing farther
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(300) {
        client.pump();
    }
    assert_eq!(hold(&mut client, 27), Some(1));

    client.send(ClientToServerMessage::SetRenderDistance(3));
    assert_eq!(hold(&mut client, 7 * 7 * 7), Some(3));

    // down to 1: the chunks at 3 are unloaded, the margin keeps those at 2
    client.send(ClientToServerMessage::SetRenderDistance(1));
    let unloads = client.wait_for("ChunkUnloads", |m| match m {
        ServerToClientMessage::ChunkUnloads(chunks) => Some(chunks.len()),
        _ => None,
    });
    assert_eq!(unloads, 7 * 7 * 7 - 5 * 5 * 5);
    assert_eq!(hold(&mut client, 5 * 5 * 5), Some(2));
}

#[test]
fn new_player_falls_onto_the_terrain_instead_of_through_it() {
    let mut server = TestServer::start(WORLD_NAME);
    let mut client = TestClient::connect(server.addr, PLAYER_ID);
    authenticate(&mut client, "faller");

    // 40 frames of 100 ms in one batch: far more than the fall from the y = 80 spawn
    let last_time_ms = 40;
    let frames = (1..=last_time_ms)
        .map(|time_ms| PlayerFrameInput {
            time_ms,
            delta_ms: 100,
            ..Default::default()
        })
        .collect();
    client.send(ClientToServerMessage::PlayerInputs(frames));
    let id = client.id;
    let position =
        client.wait_for_player("PlayerUpdate acknowledging the last frame", |m| match m {
            u if u.id == id && u.last_ack_time == last_time_ms => Some(u.movement.position),
            _ => None,
        });

    // The terrain surface is around y = 62-70; falling through it ended around y = 28
    assert!(
        (55.0..80.0).contains(&position.y),
        "player ended at y = {}",
        position.y
    );

    client.send(ClientToServerMessage::Exit);
    client.send_packets();
    server.join_after_exit();
}

fn chat_message(content: &str) -> ClientToServerMessage {
    ClientToServerMessage::ChatMessage(ChatMessageRequest {
        content: content.to_string(),
    })
}

fn received_chat(client: &mut TestClient, content: &str) -> FullChatMessage {
    let content = content.to_string();
    client.wait_for("ChatMessage", |m| match m {
        ServerToClientMessage::ChatMessage(c) if c.content == content => Some(c.clone()),
        _ => None,
    })
}

#[test]
fn chat_message_reaches_every_client_and_empty_ones_are_dropped() {
    let mut server = TestServer::start(WORLD_NAME);
    let mut alice = TestClient::connect(server.addr, PLAYER_ID);
    authenticate(&mut alice, "alice");
    let mut bob = TestClient::connect(server.addr, PLAYER_ID + 1);
    authenticate(&mut bob, "bob");

    // Rejected messages come first: the next accepted one proves they were not relayed.
    alice.send(chat_message(""));
    alice.send(chat_message("   "));
    alice.send(chat_message(
        &"x".repeat(shared::messages::CHAT_MAX_MESSAGE_LENGTH + 1),
    ));
    alice.send(chat_message("hello bob"));

    for client in [&mut alice, &mut bob] {
        let message = received_chat(client, "hello bob");
        assert_eq!(message.author, "alice");
        assert!(message.timestamp > 0);
    }
    for client in [&alice, &bob] {
        let relayed = client
            .inbox
            .iter()
            .filter(|m| matches!(m, ServerToClientMessage::ChatMessage(_)))
            .count();
        assert_eq!(relayed, 0, "a rejected message was relayed");
    }

    // A client authenticating later receives the stored history once.
    let mut carol = TestClient::connect(server.addr, PLAYER_ID + 2);
    authenticate(&mut carol, "carol");
    let replayed = received_chat(&mut carol, "hello bob");
    assert_eq!(replayed.author, "alice");
    carol.send(chat_message("hi all"));
    received_chat(&mut carol, "hi all");
    assert!(
        !carol.inbox.iter().any(
            |m| matches!(m, ServerToClientMessage::ChatMessage(c) if c.content == "hello bob")
        ),
        "the history was sent twice"
    );

    alice.send(ClientToServerMessage::Exit);
    alice.send_packets();
    server.join_after_exit();
}

#[test]
fn a_joining_player_receives_the_skins_of_the_others_and_they_receive_its_own() {
    let mut server = TestServer::start(WORLD_NAME);
    let pixels: Vec<u8> = (0..SKIN_BYTES).map(|i| (i % 251) as u8).collect();
    let mut painter = TestClient::connect(server.addr, PLAYER_ID);
    painter.wait_connected();
    painter.send(
        AuthRegisterRequest {
            username: "painter".to_string(),
            render_distance: 2,
            skin: PlayerSkin::Custom(pixels.clone()),
            proof: None,
            chunk_cache: false,
        }
        .into(),
    );
    painter.wait_for("AuthRegisterResponse", |m| match m {
        ServerToClientMessage::AuthRegisterResponse(_) => Some(()),
        _ => None,
    });
    // A skin of the wrong size is replaced by the default one
    let mut sloppy = TestClient::connect(server.addr, PLAYER_ID + 1);
    sloppy.wait_connected();
    sloppy.send(
        AuthRegisterRequest {
            username: "sloppy".to_string(),
            render_distance: 2,
            skin: PlayerSkin::Custom(vec![1; 64 * 32 * 4]),
            proof: None,
            chunk_cache: false,
        }
        .into(),
    );
    sloppy.wait_for("AuthRegisterResponse", |m| match m {
        ServerToClientMessage::AuthRegisterResponse(_) => Some(()),
        _ => None,
    });

    let mut miner = TestClient::connect(server.addr, PLAYER_ID + 2);
    miner.wait_connected();
    miner.send(
        AuthRegisterRequest {
            username: "miner".to_string(),
            render_distance: 2,
            skin: PlayerSkin::BuiltIn("Miner".to_string()),
            proof: None,
            chunk_cache: false,
        }
        .into(),
    );
    let auth = miner.wait_for("AuthRegisterResponse", |m| match m {
        ServerToClientMessage::AuthRegisterResponse(r) => Some(r.clone()),
        _ => None,
    });
    let skin_of = |name: &str| {
        auth.players
            .iter()
            .find(|p| p.name == name)
            .map(|p| p.skin.clone())
    };
    assert_eq!(skin_of("painter"), Some(PlayerSkin::Custom(pixels)));
    assert_eq!(skin_of("sloppy"), Some(PlayerSkin::default()));
    assert_eq!(
        skin_of("miner"),
        Some(PlayerSkin::BuiltIn("Miner".to_string()))
    );

    // The players already there are told of the newcomer with its skin
    let spawn = painter.wait_for("PlayerSpawn of the miner", |m| match m {
        ServerToClientMessage::PlayerSpawn(s) if s.name == "miner" => Some(s.clone()),
        _ => None,
    });
    assert_eq!(spawn.skin, PlayerSkin::BuiltIn("Miner".to_string()));

    painter.send(ClientToServerMessage::Exit);
    painter.send_packets();
    server.join_after_exit();
}

/// A player standing on the terrain at the spawn column, looking straight down. Returns the
/// frames' camera, the player's position and the block the camera points at, once the client
/// has received the chunk that holds it.
fn land_and_aim_down(client: &mut TestClient) -> (Transform, IVec3) {
    let last_time_ms = 40;
    let frames = (1..=last_time_ms)
        .map(|time_ms| PlayerFrameInput {
            time_ms,
            delta_ms: 100,
            ..Default::default()
        })
        .collect();
    client.send(ClientToServerMessage::PlayerInputs(frames));
    let id = client.id;
    let position = client.wait_for_player("PlayerUpdate acknowledging the landing", |m| match m {
        u if u.id == id && u.last_ack_time == last_time_ms => Some(u.movement.position),
        _ => None,
    });

    let camera = Transform::from_translation(position).looking_to(Vec3::NEG_Y, Vec3::Z);
    let start = Instant::now();
    loop {
        if let Some(hit) = raycast::raycast(&client.world, &camera, &position, Default::default()) {
            return (camera, hit.position);
        }
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "the block under the player never arrived"
        );
        client.pump();
    }
}

/// What `camera`, at `position`, aims at, once it is there: the block may be in a chunk next to
/// the player's, which comes later.
fn aim_at_ground(
    client: &mut TestClient,
    camera: &Transform,
    position: Vec3,
) -> raycast::RaycastResponse {
    let start = Instant::now();
    loop {
        if let Some(hit) = raycast::raycast(&client.world, camera, &position, Default::default()) {
            return hit;
        }
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "the player never aimed at the ground"
        );
        client.pump();
    }
}

/// What a client is told of a cell: a crack of it (its progress, its miner), or its block.
#[derive(Clone, Copy, Debug, PartialEq)]
enum CellNews {
    Crack(u8, Option<PlayerId>),
    Block(Option<BlockData>),
}

fn left_click_frame(time_ms: u64, camera: Transform) -> ClientToServerMessage {
    ClientToServerMessage::PlayerInputs(vec![PlayerFrameInput {
        time_ms,
        delta_ms: HIT_MS,
        inputs: [NetworkAction::LeftClick].into(),
        camera,
        ..Default::default()
    }])
}

#[test]
fn the_cracks_of_a_block_no_longer_hit_mend_a_stage_at_a_time() {
    let server = TestServer::start(WORLD_NAME);
    let mut a = TestClient::connect(server.addr, PLAYER_ID);
    authenticate(&mut a, "miner");

    let (camera, target) = land_and_aim_down(&mut a);
    let break_hits = a.world.get_block(target).unwrap().id.break_hits(None, 1);
    let break_hits = break_hits.expect("the target is breakable");
    assert!(break_hits > 3);
    // The part of the break 3 hits do, out of `BREAK_PROGRESS_FULL`
    let cracked = (u32::from(BREAK_PROGRESS_FULL) * 3 / break_hits) as u8;

    a.inbox.clear();
    for time_ms in 1000..1003 {
        a.send(left_click_frame(time_ms, camera));
    }
    // The button released, the progress climbs to `cracked`, then falls back to nothing, each
    // crack tagged with its miner, the mended ones too; the block never changes
    let start = Instant::now();
    let mut progress = Vec::new();
    while progress.last() != Some(&0) {
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "the cracks never mended: {progress:?}"
        );
        a.pump();
        assert!(a.take_updates_for(target).is_empty(), "no block update");
        for (crack, miner) in a.take_cracks_for(target) {
            assert_eq!(miner, Some(PLAYER_ID), "the miner's crack");
            progress.push(crack);
        }
    }
    // The hits of one tick reach the client as one update
    let top = progress.iter().position(|&p| p == cracked).unwrap();
    assert!(
        progress[..=top].windows(2).all(|w| w[1] > w[0]),
        "{progress:?}"
    );
    assert!(
        progress[top..].windows(2).all(|w| w[1] < w[0]),
        "{progress:?}"
    );
    assert!(
        progress.len() - top > 2,
        "gradual, not at once: {progress:?}"
    );
    assert_eq!(a.world.crack(target), None);
    assert!(a.world.get_block(target).is_some(), "the block stands");
}

#[test]
fn a_block_mined_reaches_every_client_as_cracks_then_an_update_and_never_as_a_whole_chunk() {
    let mut server = TestServer::start(WORLD_NAME);
    let mut a = TestClient::connect(server.addr, PLAYER_ID);
    authenticate(&mut a, "miner");
    let mut b = TestClient::connect(server.addr, PLAYER_ID + 1);
    authenticate(&mut b, "watcher");
    step_aside(&mut b);

    let (camera, target) = land_and_aim_down(&mut a);
    let target_chunk = shared::world::global_block_to_chunk_pos(&target);
    let start = Instant::now();
    while !b.world.is_chunk_loaded(target_chunk) {
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "the watcher never received the chunk of the target"
        );
        b.pump();
    }
    let block = *a.world.get_block(target).unwrap();
    let break_hits = block
        .id
        .break_hits(None, 1)
        .expect("the target is breakable");

    // One hit per message: each one holds the button for `HIT_MS`.
    a.inbox.clear();
    b.inbox.clear();
    let mut sequence = Vec::new();
    let breaking_started = Instant::now();
    for time_ms in 1000.. {
        assert!(
            breaking_started.elapsed() < WAIT_TIMEOUT,
            "the block was not broken within {WAIT_TIMEOUT:?}: {} updates, camera {camera:?}, target {target}",
            sequence.len()
        );
        a.send(left_click_frame(time_ms, camera));
        let news = a.wait_for("a crack or an update of the target", |m| {
            let bytes = || game_message_to_payload(m.clone()).len();
            match m {
                ServerToClientMessage::BlockCracks(batch) => batch
                    .iter()
                    .find(|crack| crack.position == target)
                    .map(|crack| (CellNews::Crack(crack.progress, crack.miner), bytes())),
                ServerToClientMessage::BlockUpdates(batch) => batch
                    .updates
                    .iter()
                    .find(|u| u.position == target)
                    .map(|u| (CellNews::Block(u.block), bytes())),
                _ => None,
            }
        });
        sequence.push(news);
        if news.0 == CellNews::Block(None) {
            break;
        }
    }

    // Each hit but the last cracks it, by its miner, and changes no block; the last breaks it
    let expected: Vec<CellNews> = (1..break_hits)
        .map(|hits| {
            let progress = (u32::from(BREAK_PROGRESS_FULL) * hits / break_hits) as u8;
            CellNews::Crack(progress, Some(PLAYER_ID))
        })
        .chain([CellNews::Block(None)])
        .collect();
    let seen_by_a: Vec<CellNews> = sequence.iter().map(|(news, _)| *news).collect();
    assert_eq!(seen_by_a, expected);
    assert!(a.world.get_block(target).is_none());
    assert_eq!(a.world.crack(target), None);

    // The watcher sees exactly the same states, in the same order.
    let start = Instant::now();
    let mut seen_by_b = b.take_news_of(target);
    while seen_by_b.last() != Some(&CellNews::Block(None)) {
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "the watcher did not see the block break"
        );
        b.pump();
        seen_by_b.extend(b.take_news_of(target));
    }
    assert_eq!(seen_by_b, seen_by_a);
    assert!(b.world.get_block(target).is_none());

    // No chunk was ever sent twice to either client, and none was re-sent after the change.
    for client in [&a, &b] {
        let mut arrivals = client.chunk_arrivals.clone();
        arrivals.sort_by_key(|p| (p.x, p.y, p.z));
        let total = arrivals.len();
        arrivals.dedup();
        assert_eq!(
            arrivals.len(),
            total,
            "client {} got a chunk twice",
            client.id
        );
    }

    // Size of a progress update against the whole chunk the old protocol re-sent each tick.
    let whole_chunk = ServerToClientMessage::WorldUpdate(shared::messages::WorldUpdate {
        new_map: [(target_chunk, a.world.chunk(target_chunk).unwrap().clone())].into(),
        ..Default::default()
    });
    let chunk_bytes = game_message_to_payload(whole_chunk).len();
    let largest_update = sequence.iter().map(|(_, bytes)| *bytes).max().unwrap();
    assert!(
        largest_update < chunk_bytes,
        "update of {largest_update} bytes against a chunk of {chunk_bytes} bytes"
    );

    a.send(ClientToServerMessage::Exit);
    a.send_packets();
    server.join_after_exit();
}

#[test]
fn a_block_broken_in_one_session_is_still_broken_after_a_restart() {
    let mut first = TestServer::start(WORLD_NAME);
    let mut client = TestClient::connect(first.addr, PLAYER_ID);
    authenticate(&mut client, "miner");
    let (camera, target) = land_and_aim_down(&mut client);
    let target_chunk = shared::world::global_block_to_chunk_pos(&target);

    let breaking_started = Instant::now();
    for time_ms in 1000.. {
        assert!(
            breaking_started.elapsed() < WAIT_TIMEOUT,
            "the block was not broken within {WAIT_TIMEOUT:?}: camera {camera:?}, target {target}"
        );
        client.send(left_click_frame(time_ms, camera));
        // A hit that does not break the block cracks it, and sends no block update. Water next
        // to the block may flow into it within the tick that breaks it: the update then carries
        // the water instead of air
        let broken = client.wait_for("a crack or a BlockUpdates for the target", |m| match m {
            ServerToClientMessage::BlockCracks(batch) => batch
                .iter()
                .any(|crack| crack.position == target)
                .then_some(false),
            ServerToClientMessage::BlockUpdates(batch) => batch
                .updates
                .iter()
                .find(|u| u.position == target)
                .map(|u| u.block.is_none_or(|block| block.id == BlockId::Water)),
            _ => None,
        });
        if broken {
            break;
        }
    }

    client.send(ClientToServerMessage::SaveWorldRequest);
    client.send_packets();
    let start = Instant::now();
    while first.chunk_files().is_empty() {
        assert!(start.elapsed() < WAIT_TIMEOUT, "no chunk file was written");
        client.pump();
    }
    assert!(first.world_dir().join("world.ron").is_file());

    // The server stops: once its thread has ended, everything is on disk, nothing to wait for.
    client.send(ClientToServerMessage::Exit);
    client.send_packets();
    first.join_after_exit();
    let region_file = region_file_name(region_of(target_chunk));
    assert!(first.chunk_files().contains(&region_file));
    assert!(!first
        .chunk_files()
        .iter()
        .any(|name| name.ends_with(".tmp")));

    let mut second = TestServer::start_in(first.tmp, WORLD_NAME);
    let mut client = TestClient::connect(second.addr, PLAYER_ID);
    authenticate(&mut client, "miner");
    let start = Instant::now();
    while !client.world.is_chunk_loaded(target_chunk) {
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "the chunk of the target never arrived"
        );
        client.pump();
    }
    assert!(
        client.world.get_block(target).is_none(),
        "the block is back after the restart"
    );

    client.send(ClientToServerMessage::Exit);
    client.send_packets();
    second.join_after_exit();
}

#[test]
fn a_player_is_sent_its_own_inventory_and_not_the_others() {
    let mut server = TestServer::start(WORLD_NAME);
    let mut a = TestClient::connect(server.addr, PLAYER_ID);
    authenticate(&mut a, "first");
    let mut b = TestClient::connect(server.addr, PLAYER_ID + 1);
    authenticate(&mut b, "second");

    let inventory_of = |client: &mut TestClient, id| {
        client.wait_for_player("a view of the player", |u| {
            (u.id == id).then(|| u.inventory.clone())
        })
    };
    assert!(inventory_of(&mut a, PLAYER_ID).is_some());
    assert_eq!(inventory_of(&mut a, PLAYER_ID + 1), None);
    assert!(inventory_of(&mut b, PLAYER_ID + 1).is_some());
    assert_eq!(inventory_of(&mut b, PLAYER_ID), None);

    a.send(ClientToServerMessage::Exit);
    a.send_packets();
    server.join_after_exit();
}

/// Hits the block at `target` with `camera` until it breaks, one hit per message.
fn break_aimed_block(client: &mut TestClient, camera: Transform, target: IVec3) {
    let breaking_started = Instant::now();
    for time_ms in 1000.. {
        assert!(
            breaking_started.elapsed() < WAIT_TIMEOUT,
            "the block was not broken within {WAIT_TIMEOUT:?}: camera {camera:?}, target {target}"
        );
        client.send(left_click_frame(time_ms, camera));
        // A hit that does not break the block cracks it, and sends no block update. Water next
        // to the block may flow into it within the tick that breaks it: the update then carries
        // the water instead of air
        let broken = client.wait_for("a crack or a BlockUpdates for the target", |m| match m {
            ServerToClientMessage::BlockCracks(batch) => batch
                .iter()
                .any(|crack| crack.position == target)
                .then_some(false),
            ServerToClientMessage::BlockUpdates(batch) => batch
                .updates
                .iter()
                .find(|u| u.position == target)
                .map(|u| u.block.is_none_or(|block| block.id == BlockId::Water)),
            _ => None,
        });
        if broken {
            return;
        }
    }
}

/// Pumps until `client` knows of water at `position`, and returns its level.
fn wait_for_water(client: &mut TestClient, position: IVec3) -> u8 {
    let start = Instant::now();
    loop {
        if let Some(block) = client
            .world
            .get_block(position)
            .filter(|block| block.id == BlockId::Water)
        {
            return block.level;
        }
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "client {} never saw water at {position}",
            client.id
        );
        client.pump();
    }
}

#[test]
fn water_flows_into_a_broken_block_next_to_it_for_every_client() {
    // A first session finds the block under the player and saves its chunk
    let mut first = TestServer::start(WORLD_NAME);
    let mut client = TestClient::connect(first.addr, PLAYER_ID);
    authenticate(&mut client, "miner");
    let (_, target) = land_and_aim_down(&mut client);
    client.send(ClientToServerMessage::SaveWorldRequest);
    client.send_packets();
    let start = Instant::now();
    while first.chunk_files().is_empty() {
        assert!(start.elapsed() < WAIT_TIMEOUT, "no chunk file was written");
        client.pump();
    }
    client.send(ClientToServerMessage::Exit);
    client.send_packets();
    first.join_after_exit();

    // A source next to that block, in the saved chunk
    let source = target + IVec3::X;
    let source_chunk = global_block_to_chunk_pos(&source);
    let chunks_dir = first.world_dir().join("chunks");
    let mut chunk = read_chunk(&chunks_dir, source_chunk).unwrap();
    chunk.set(
        to_local_pos(&source),
        BlockData::new(BlockId::Water, BlockDirection::Front),
    );
    write_chunk_in_region(&chunks_dir, source_chunk, &chunk).unwrap();

    let mut second = TestServer::start_in(first.tmp, WORLD_NAME);
    let mut miner = TestClient::connect(second.addr, PLAYER_ID);
    authenticate(&mut miner, "miner");
    let mut watcher = TestClient::connect(second.addr, PLAYER_ID + 1);
    authenticate(&mut watcher, "watcher");
    step_aside(&mut watcher);
    let (camera, aimed) = land_and_aim_down(&mut miner);
    assert_eq!(aimed, target);

    break_aimed_block(&mut miner, camera, target);

    assert_eq!(wait_for_water(&mut miner, target), 1);
    assert_eq!(wait_for_water(&mut watcher, target), 1);

    miner.send(ClientToServerMessage::Exit);
    miner.send_packets();
    second.join_after_exit();
}

/// Authenticates and returns where the server spawned this client's player.
fn join(client: &mut TestClient, username: &str) -> Vec3 {
    client.wait_connected();
    client.send(auth_request(username));
    let id = client.id;
    client.wait_for("AuthRegisterResponse", |m| match m {
        ServerToClientMessage::AuthRegisterResponse(response) => response
            .players
            .iter()
            .find(|player| player.id == id)
            .map(|player| player.data.position),
        _ => None,
    })
}

/// Sends an input and waits for the server to acknowledge it: every message the server sent
/// before on the standard channel has then arrived.
fn sync_with_server(client: &mut TestClient, time_ms: u64) {
    let id = client.id;
    client.send(inputs_at(time_ms));
    client.wait_for_player("PlayerUpdate acknowledging the input", |m| match m {
        u if u.id == id && u.last_ack_time == time_ms => Some(()),
        _ => None,
    });
}

fn spawns_received(client: &TestClient) -> Vec<u64> {
    client
        .inbox
        .iter()
        .filter_map(|message| match message {
            ServerToClientMessage::PlayerSpawn(spawn) => Some(spawn.id),
            _ => None,
        })
        .collect()
}

#[test]
fn a_joining_player_is_announced_once_with_its_own_position() {
    // the first player flies away with /gamemode, an operator's command
    let server = TestServer::start_dedicated_with_ops(WORLD_NAME, r#"["first"]"#);
    let mut first = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut first, "first");
    // Away from the spawn point, where the second player will appear
    fly_away(&mut first, 1);
    sync_with_server(&mut first, 100);
    first
        .inbox
        .retain(|message| !matches!(message, ServerToClientMessage::PlayerSpawn(_)));

    let mut second = TestClient::connect(server.addr, PLAYER_ID + 1);
    let second_id = second.id;
    let second_spawn = join(&mut second, "second");

    let announced = first.wait_for("PlayerSpawn of the second player", |m| match m {
        ServerToClientMessage::PlayerSpawn(spawn) if spawn.id == second_id => Some(spawn.clone()),
        _ => None,
    });
    assert_eq!(announced.name, "second");
    assert_eq!(announced.data.position, second_spawn);

    // Nobody else is announced again: the first player keeps its own position everywhere
    sync_with_server(&mut first, 101);
    assert_eq!(spawns_received(&first), Vec::<u64>::new());
    sync_with_server(&mut second, 1);
    assert_eq!(spawns_received(&second), vec![second_id]);
}

#[test]
fn a_dedicated_server_outlives_the_exit_of_a_player_and_saves_it() {
    let server = TestServer::start_dedicated(WORLD_NAME);
    let mut leaving = TestClient::connect(server.addr, PLAYER_ID);
    let mut staying = TestClient::connect(server.addr, PLAYER_ID + 1);
    join(&mut leaving, "leaving");
    join(&mut staying, "staying");

    // A save request is the privilege of the solo player: a dedicated server ignores it
    staying.send(ClientToServerMessage::SaveWorldRequest);
    leaving.send(ClientToServerMessage::Exit);
    let start = Instant::now();
    while !leaving.client.is_disconnected() {
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "the leaving client was not disconnected within {WAIT_TIMEOUT:?}"
        );
        leaving.pump();
    }

    sync_with_server(&mut staying, 1);
    let player_file = server
        .world_dir()
        .join("players")
        .join(format!("{PLAYER_ID}.ron"));
    let start = Instant::now();
    while !player_file.exists() {
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "{} was not written within {WAIT_TIMEOUT:?}",
            player_file.display()
        );
        staying.pump();
    }
}

/// Starts a solo server whose save already holds player `PLAYER_ID` with `inventory`.
fn start_with_inventory(inventory: Inventory) -> TestServer {
    let tmp = tempfile::tempdir().unwrap();
    let players_dir = tmp.path().join("saves").join(WORLD_NAME).join("players");
    std::fs::create_dir_all(&players_dir).unwrap();
    let mut player = Player::new(
        PLAYER_ID,
        "crafter".into(),
        Vec3::new(0., 80., 0.),
        Transform::default(),
    );
    player.inventory = inventory;
    std::fs::write(
        players_dir.join(format!("{PLAYER_ID}.ron")),
        ron::ser::to_string(&player).unwrap(),
    )
    .unwrap();
    TestServer::start_in(tmp, WORLD_NAME)
}

/// Sends one input holding `actions` and returns the inventory the server acknowledges it with.
fn send_inventory_actions(
    client: &mut TestClient,
    time_ms: u64,
    actions: Vec<InventoryAction>,
) -> Inventory {
    client.send(ClientToServerMessage::PlayerInputs(vec![
        PlayerFrameInput {
            time_ms,
            delta_ms: 16,
            inventory_actions: actions,
            ..Default::default()
        },
    ]));
    let id = client.id;
    client.wait_for_player("PlayerUpdate acknowledging the actions", |m| match m {
        u if u.id == id && u.last_ack_time == time_ms => u.inventory.clone(),
        _ => None,
    })
}

fn stack(item_id: ItemId, nb: u32) -> ItemStack {
    ItemStack {
        item_id,
        item_type: item_id.get_default_type(),
        nb,
    }
}

#[test]
fn inventory_clicks_quick_moves_and_hotbar_swaps_are_applied_by_the_server() {
    let mut inventory = Inventory::new();
    inventory.inner.insert(0, stack(ItemId::Dirt, 5));
    inventory.inner.insert(2, stack(ItemId::Stick, 3));
    let server = start_with_inventory(inventory);
    let mut client = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut client, "crafter");

    let inventory = send_inventory_actions(
        &mut client,
        1,
        vec![
            InventoryAction::LeftClickSlot(0),
            InventoryAction::LeftClickSlot(7),
            InventoryAction::LeftClickSlot(MAX_INVENTORY_SLOTS + 50),
        ],
    );

    let mut expected = Inventory::new();
    expected.inner.insert(7, stack(ItemId::Dirt, 5));
    expected.inner.insert(2, stack(ItemId::Stick, 3));
    assert_eq!(inventory, expected);

    // The dirt goes to the main inventory, out of the hotbar
    let inventory = send_inventory_actions(
        &mut client,
        2,
        vec![
            InventoryAction::LeftClickSlot(7),
            InventoryAction::LeftClickSlot(20),
        ],
    );
    let mut expected = Inventory::new();
    expected.inner.insert(20, stack(ItemId::Dirt, 5));
    expected.inner.insert(2, stack(ItemId::Stick, 3));
    assert_eq!(inventory, expected);

    let inventory = send_inventory_actions(
        &mut client,
        3,
        vec![
            // The dirt goes to the first free slot of the hotbar
            InventoryAction::QuickMoveSlot(20),
            // The stick trades places with the empty slot 9
            InventoryAction::SwapWithHotbar { slot: 9, hotbar: 2 },
        ],
    );

    let mut expected = Inventory::new();
    expected.inner.insert(0, stack(ItemId::Dirt, 5));
    expected.inner.insert(9, stack(ItemId::Stick, 3));
    assert_eq!(inventory, expected);
}

#[test]
fn the_others_see_the_item_of_the_selected_hotbar_slot_in_a_players_hand() {
    let mut inventory = Inventory::new();
    inventory.inner.insert(0, stack(ItemId::Dirt, 5));
    inventory.inner.insert(2, stack(ItemId::Stick, 3));
    let server = start_with_inventory(inventory);
    let mut holder = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut holder, "crafter");
    let mut watcher = TestClient::connect(server.addr, PLAYER_ID + 1);
    join(&mut watcher, "watcher");

    // The holder selects a slot, then another: the watcher sees each item in its hand, and an
    // empty slot leaves the hand empty
    for (time_ms, slot, held) in [
        (1, 2, Some(ItemId::Stick)),
        (2, 0, Some(ItemId::Dirt)),
        (3, 5, None),
    ] {
        holder.send(ClientToServerMessage::PlayerInputs(vec![
            PlayerFrameInput {
                time_ms,
                delta_ms: 16,
                hotbar_slot: slot,
                ..Default::default()
            },
        ]));
        holder.send_packets();
        // the others are not told which input of a player the server simulated: the item is
        // waited for
        watcher.wait_for_player(&format!("the holder with slot {slot} selected"), |u| {
            (u.id == PLAYER_ID && u.held.map(|held| held.item) == held).then_some(())
        });
    }
}

#[test]
fn a_piece_of_armour_is_put_on_saved_and_seen_by_the_others() {
    let helmet = ArmourPiece::Helmet.slot();
    let mut inventory = Inventory::new();
    inventory.inner.insert(0, stack(ItemId::IronHelmet, 1));
    inventory
        .inner
        .insert(ArmourPiece::Boots.slot(), stack(ItemId::LeatherBoots, 1));
    // The boots were worn when the player was saved
    let server = start_with_inventory(inventory);
    let mut wearer = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut wearer, "crafter");
    let mut watcher = TestClient::connect(server.addr, PLAYER_ID + 1);
    join(&mut watcher, "watcher");

    // The helmet goes to its slot, refused in that of the leggings
    let inventory = send_inventory_actions(
        &mut wearer,
        1,
        vec![
            InventoryAction::SwapWithHotbar {
                slot: ArmourPiece::Leggings.slot(),
                hotbar: 0,
            },
            InventoryAction::QuickMoveSlot(0),
        ],
    );
    assert_eq!(inventory.inner[&helmet], stack(ItemId::IronHelmet, 1));
    assert_eq!(inventory.inner.len(), 2);
    let expected = WornArmour([
        Some(ItemId::IronHelmet),
        None,
        None,
        Some(ItemId::LeatherBoots),
    ]);
    watcher.wait_for_player("the wearer in its armour", |m| match m {
        u if u.id == PLAYER_ID && u.worn == expected => Some(()),
        _ => None,
    });
}

#[test]
fn the_others_see_the_accessories_worn_in_the_open_passive_slots() {
    use shared::players::accessories::{WornPassives, PASSIVE_SLOT_START};
    let mut inventory = Inventory::new();
    inventory.inner.insert(0, stack(ItemId::GripGloves, 1));
    inventory
        .inner
        .insert(PASSIVE_SLOT_START, stack(ItemId::KneePads, 1));
    // In the third passive slot, closed without a buckle: not seen
    inventory
        .inner
        .insert(PASSIVE_SLOT_START + 2, stack(ItemId::CramponSoles, 1));
    let server = start_with_inventory(inventory);
    let mut wearer = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut wearer, "crafter");
    let mut watcher = TestClient::connect(server.addr, PLAYER_ID + 1);
    join(&mut watcher, "watcher");

    // The gloves put on with a shift-click go to the second slot
    let inventory = send_inventory_actions(&mut wearer, 1, vec![InventoryAction::QuickMoveSlot(0)]);
    assert_eq!(
        inventory.inner[&(PASSIVE_SLOT_START + 1)],
        stack(ItemId::GripGloves, 1)
    );
    let expected = WornPassives([Some(ItemId::KneePads), Some(ItemId::GripGloves), None, None]);
    watcher.wait_for_player("the wearer in its accessories", |m| match m {
        u if u.id == PLAYER_ID && u.passives == expected => Some(()),
        _ => None,
    });
}

#[test]
fn a_player_who_joins_later_sees_the_armour_and_the_held_item_of_those_there() {
    let mut inventory = Inventory::new();
    inventory.inner.insert(2, stack(ItemId::IronSword, 1));
    inventory
        .inner
        .insert(ArmourPiece::Helmet.slot(), stack(ItemId::IronHelmet, 1));
    let server = start_with_inventory(inventory);
    let mut first = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut first, "crafter");
    let mut second = TestClient::connect(server.addr, PLAYER_ID + 1);
    join(&mut second, "watcher");

    // Both ways: the first in its armour, its sword in hand, and the second with neither
    for (sees, seen, slot, held, helmet) in [
        (0, 1, 2, Some(ItemId::IronSword), Some(ItemId::IronHelmet)),
        (1, 0, 0, None, None),
    ] {
        let clients = [&mut second, &mut first];
        let id = clients[seen].id;
        clients[seen].send(ClientToServerMessage::PlayerInputs(vec![
            PlayerFrameInput {
                time_ms: 1,
                delta_ms: 16,
                hotbar_slot: slot,
                ..Default::default()
            },
        ]));
        clients[seen].send_packets();
        clients[sees].wait_for_player("the other player as it is", |m| match m {
            u if u.id == id && u.held.map(|held| held.item) == held => {
                assert_eq!(u.worn, WornArmour([helmet, None, None, None]));
                Some(())
            }
            _ => None,
        });
    }
}

#[test]
fn a_player_killed_drops_its_armour_and_what_its_engraving_table_holds() {
    use shared::players::inventory::ENGRAVING_SLOT;
    let carried = [
        (0, ItemId::Dirt),
        (ArmourPiece::Helmet.slot(), ItemId::IronHelmet),
        (ArmourPiece::Boots.slot(), ItemId::LeatherBoots),
        (ENGRAVING_SLOT, ItemId::IronSword),
    ];
    let mut inventory = Inventory::new();
    for (slot, item) in carried {
        inventory.inner.insert(slot, stack(item, 1));
    }
    let server = start_with_inventory(inventory);
    let mut victim = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut victim, "crafter");
    let mut time_ms = 1;
    let mut update = play(&mut victim, time_ms, &[&[]]);
    // It falls from 30 blocks above where it stands
    for mode in ["creative", "survival"] {
        set_game_mode(&mut victim, mode);
        let mut frames: Vec<&[NetworkAction]> = vec![&[]; 40];
        if mode == "creative" {
            frames = vec![&[NetworkAction::ToggleFlyMode]];
            frames.extend([&[NetworkAction::JumpOrFlyUp][..]; 15]);
        }
        time_ms += 100;
        update = play(&mut victim, time_ms, &frames);
    }
    assert_eq!(update.health, 0);

    let mut missing: Vec<ItemId> = carried.map(|(_, item)| item).to_vec();
    while !missing.is_empty() {
        let items: Vec<ItemId> = victim.wait_for("the items it dropped", |m| match m {
            ServerToClientMessage::DroppedItems(items) if !items.upserts.is_empty() => {
                let items = items.upserts.iter();
                Some(items.map(|(_, item)| item.stack.item_id).collect())
            }
            _ => None,
        });
        missing.retain(|item| !items.contains(item));
    }
    victim.send(ClientToServerMessage::Respawn);
    let id = victim.id;
    victim.wait_for_player("the respawned player, with nothing on it", |m| match m {
        u if u.id == id && u.health > 0 => (u.worn == WornArmour::default()).then_some(()),
        _ => None,
    });
}

/// `world.ron` and the file of a player as commit c0e3a7c7 wrote them: without the game mode, the
/// boss and the dungeons of the world, nor the growth, the owner and the tier of its mobs, nor the
/// experience, the armour and the progress of the player.
const FORMER_WORLD: &str = r#"(
    format_version: 5,
    name: "session-test",
    seed: (147),
    time: 1200,
    mobs: {
        7: (
            kind: Sheep,
            target: None,
            action: Idle,
            position: (4.5, 80.0, 4.5),
            rotation: (0.0, 0.0, 0.0, 1.0),
            height: 1.3,
            width: 0.9,
            on_ground: true,
            velocity: (0.0, 0.0, 0.0),
            depth: 0.9,
            action_ticks: 0,
            damage: 2,
            sheared: true,
            passes: 0,
        ),
    },
    dropped_items: [],
    weather: Some((kind: Rain, ticks_left: 5000)),
    generation: (preset: Default, villages: true),
    difficulty: Peaceful,
)"#;
const FORMER_PLAYER: &str = r#"(
    id: 42,
    name: "crafter",
    position: (0.5, 90.0, 0.5),
    camera_transform: (
        translation: (0.5, 90.6, 0.5),
        rotation: (0.0, 0.0, 0.0, 1.0),
        scale: (1.0, 1.0, 1.0),
    ),
    velocity: (0.0, 0.0, 0.0),
    on_ground: false,
    is_flying: true,
    is_sprinting: false,
    is_sneaking: false,
    is_swimming: false,
    fall_distance: 0.0,
    game_mode: Creative,
    health: 13,
    death_cause: None,
    food: 11,
    saturation: 2.5,
    exhaustion: 0.5,
    inventory: (
        inner: {
            0: (item_id: IronPickaxe, item_type: Tool(wear: 12), nb: 1),
            9: (item_id: Cobblestone, item_type: Block(Cobblestone), nb: 33),
            30: (item_id: Stick, item_type: Generic, nb: 4),
        },
        floating: None,
        open_table: None,
        open_chest: None,
        open_furnace: None,
    ),
    height: 1.8,
    width: 0.8,
    last_input_processed: 987654,
)"#;

#[test]
fn a_world_and_a_player_saved_before_the_progression_still_load() {
    let tmp = tempfile::tempdir().unwrap();
    let world_dir = tmp.path().join("saves").join(WORLD_NAME);
    std::fs::create_dir_all(world_dir.join("players")).unwrap();
    std::fs::write(world_dir.join("world.ron"), FORMER_WORLD).unwrap();
    let player_file = world_dir.join("players").join(format!("{PLAYER_ID}.ron"));
    std::fs::write(&player_file, FORMER_PLAYER).unwrap();

    let mut server = TestServer::start_in(tmp, WORLD_NAME);
    let mut client = TestClient::connect(server.addr, PLAYER_ID);
    let position = join(&mut client, "crafter");
    assert_eq!(position, Vec3::new(0.5, 90.0, 0.5));
    let update = play(&mut client, 1, &[&[]]);
    assert_eq!(update.game_mode, GameMode::Creative);
    // A peaceful world gives health and food back meanwhile
    assert!((13..20).contains(&update.health), "{}", update.health);
    assert_eq!(update.worn, WornArmour::default());
    client.send(ClientToServerMessage::Exit);
    client.send_packets();
    server.join_after_exit();

    // Saved again by this version, with all it held
    let saved = std::fs::read_to_string(player_file).unwrap();
    let saved: Player = ron::de::from_str(&saved).unwrap();
    assert!((11..20).contains(&saved.food), "{}", saved.food);
    let pickaxe = saved.inventory.inner[&0];
    assert_eq!(pickaxe.item_id, ItemId::IronPickaxe);
    assert_eq!(pickaxe.item_type, ItemType::Tool { wear: 12 });
    assert_eq!(saved.inventory.inner[&9], stack(ItemId::Cobblestone, 33));
    assert_eq!(saved.inventory.inner[&30], stack(ItemId::Stick, 4));
    let world = std::fs::read_to_string(server.world_dir().join("world.ron")).unwrap();
    for kept in ["Peaceful", "Sheep", "sheared: true"] {
        assert!(world.contains(kept), "{kept} is gone: {world}");
    }
    assert!(
        !world.contains("dungeons: true"),
        "dungeons in an old world"
    );
}

#[test]
fn a_log_is_crafted_into_planks() {
    let mut inventory = Inventory::new();
    inventory.inner.insert(0, stack(ItemId::OakLog, 1));
    let server = start_with_inventory(inventory);
    let mut client = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut client, "crafter");

    let inventory = send_inventory_actions(
        &mut client,
        1,
        vec![
            InventoryAction::LeftClickSlot(0),
            InventoryAction::LeftClickSlot(grid_slot(0, 0)),
            InventoryAction::TakeCraftResult,
            InventoryAction::LeftClickSlot(1),
        ],
    );

    let mut expected = Inventory::new();
    expected.inner.insert(1, stack(ItemId::OakPlanks, 4));
    assert_eq!(inventory, expected);
}

#[test]
fn a_furnace_is_crafted_at_a_table() {
    let mut inventory = Inventory::new();
    inventory.inner.insert(0, stack(ItemId::CraftingTable, 1));
    inventory.inner.insert(1, stack(ItemId::Cobblestone, 8));
    let server = start_with_inventory(inventory);
    let mut client = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut client, "crafter");

    // Place the table on the ground, two blocks ahead
    let (down, _) = land_and_aim_down(&mut client);
    let position = down.translation;
    let camera = Transform::from_translation(position)
        .looking_at(position + Vec3::new(0., -1.6, 2.), Vec3::Y);
    let ground = aim_at_ground(&mut client, &camera, position);
    let table = ground.position + ground.face.to_ivec3();
    let place = PlayerFrameInput {
        time_ms: 100,
        delta_ms: 16,
        inputs: [NetworkAction::RightClick].into(),
        camera,
        hotbar_slot: 0,
        ..Default::default()
    };

    let ring = [
        (0, 0),
        (0, 1),
        (0, 2),
        (1, 0),
        (1, 2),
        (2, 0),
        (2, 1),
        (2, 2),
    ];
    let mut actions = vec![
        InventoryAction::OpenCraftingTable(table),
        InventoryAction::LeftClickSlot(1),
    ];
    actions.extend(
        ring.iter()
            .map(|&(row, col)| InventoryAction::RightClickSlot(grid_slot(row, col))),
    );
    actions.extend([
        InventoryAction::TakeCraftResult,
        InventoryAction::LeftClickSlot(2),
        InventoryAction::Close,
    ]);
    let craft = PlayerFrameInput {
        time_ms: 101,
        delta_ms: 16,
        camera,
        inventory_actions: actions,
        ..Default::default()
    };
    client.send(ClientToServerMessage::PlayerInputs(vec![place, craft]));
    let id = client.id;
    let inventory = client.wait_for_player("PlayerUpdate acknowledging the craft", |m| match m {
        u if u.id == id && u.last_ack_time == 101 => Some(u.inventory.clone()),
        _ => None,
    });

    let mut expected = Inventory::new();
    expected.inner.insert(2, stack(ItemId::Furnace, 1));
    assert_eq!(inventory, Some(expected));
}

#[test]
fn a_furnace_fed_through_its_slots_lights_for_every_client_and_its_player_sees_it_burn() {
    let mut inventory = Inventory::new();
    inventory.inner.insert(0, stack(ItemId::Furnace, 1));
    inventory.inner.insert(1, stack(ItemId::Sand, 2));
    inventory.inner.insert(2, stack(ItemId::Coal, 1));
    let server = start_with_inventory(inventory);
    let mut client = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut client, "crafter");

    // Place the furnace on the ground, two blocks ahead toward -Z
    let (down, _) = land_and_aim_down(&mut client);
    let position = down.translation;
    let camera = Transform::from_translation(position)
        .looking_at(position + Vec3::new(0., -1.6, -2.), Vec3::Y);
    let ground = aim_at_ground(&mut client, &camera, position);
    let furnace = ground.position + ground.face.to_ivec3();
    let place = PlayerFrameInput {
        time_ms: 100,
        delta_ms: 16,
        inputs: [NetworkAction::RightClick].into(),
        camera,
        hotbar_slot: 0,
        ..Default::default()
    };
    // The sand smelts and goes to the input, the coal burns and goes to the fuel slot
    let fill = PlayerFrameInput {
        time_ms: 101,
        delta_ms: 16,
        camera,
        inventory_actions: vec![
            InventoryAction::OpenFurnace(furnace),
            InventoryAction::QuickMoveSlot(1),
            InventoryAction::QuickMoveSlot(2),
        ],
        ..Default::default()
    };
    client.send(ClientToServerMessage::PlayerInputs(vec![place, fill]));

    let id = client.id;
    let burning = client.wait_for_player("a PlayerUpdate with the furnace burning", |m| match m {
        u if u.id == id => u.open_furnace.clone().filter(|furnace| furnace.is_lit()),
        _ => None,
    });
    assert_eq!(burning.input.map(|input| input.item_id), Some(ItemId::Sand));
    assert_eq!(burning.fuel, None);
    assert!(burning.cook > 0);

    // Lit, it still faces the player, toward +Z
    let start = Instant::now();
    while client.world.get_block(furnace).map(|block| block.id) != Some(BlockId::LitFurnace) {
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "the lit furnace never reached the client"
        );
        client.pump();
    }
    assert_eq!(
        client.world.get_block(furnace).copied(),
        Some(BlockData::new(BlockId::LitFurnace, BlockDirection::Back))
    );
}

#[test]
fn a_bucket_pours_water_that_spreads_and_takes_it_back_dropping_what_does_not_fit() {
    // A full inventory: a water bucket, two buckets, and dirt
    let mut inventory = Inventory::new();
    inventory.inner.insert(0, stack(ItemId::WaterBucket, 1));
    inventory.inner.insert(1, stack(ItemId::Bucket, 2));
    for slot in 2..MAX_INVENTORY_SLOTS {
        inventory.inner.insert(slot, stack(ItemId::Dirt, 64));
    }
    let server = start_with_inventory(inventory);
    let mut client = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut client, "crafter");

    // Pour the water on the ground, two blocks ahead
    let (down, _) = land_and_aim_down(&mut client);
    let position = down.translation;
    let camera = Transform::from_translation(position)
        .looking_at(position + Vec3::new(0., -1.6, -2.), Vec3::Y);
    let ground = aim_at_ground(&mut client, &camera, position);
    let water = ground.position + ground.face.to_ivec3();
    let right_click = |time_ms, hotbar_slot| PlayerFrameInput {
        time_ms,
        delta_ms: 16,
        inputs: [NetworkAction::RightClick].into(),
        camera,
        hotbar_slot,
        ..Default::default()
    };
    client.send(ClientToServerMessage::PlayerInputs(vec![right_click(
        100, 0,
    )]));
    assert_eq!(wait_for_water(&mut client, water), 0);
    // The flow spreads it into the cells beside it that are free
    let beside = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z].map(|side| water + side);
    let free: Vec<IVec3> = beside
        .into_iter()
        .filter(|&cell| client.world.get_block(cell).is_none())
        .collect();
    assert!(!free.is_empty(), "the water is walled in");
    for cell in free {
        assert_eq!(wait_for_water(&mut client, cell), 1, "{cell}");
    }

    // Released, then the stack of buckets takes the source back
    let released = PlayerFrameInput {
        time_ms: 101,
        delta_ms: 16,
        camera,
        ..Default::default()
    };
    client.send(ClientToServerMessage::PlayerInputs(vec![
        released,
        right_click(102, 1),
    ]));
    let id = client.id;
    let inventory = client.wait_for_player("PlayerUpdate acknowledging the bucket", |m| match m {
        u if u.id == id && u.last_ack_time == 102 => u.inventory.clone(),
        _ => None,
    });
    assert_eq!(inventory.inner[&0], stack(ItemId::Bucket, 1));
    assert_eq!(inventory.inner[&1], stack(ItemId::Bucket, 1));
    assert!(inventory
        .inner
        .values()
        .all(|held| held.item_id != ItemId::WaterBucket));

    // The water bucket, with no room for it, lands on the ground
    let thrown = client.wait_for("the water bucket dropped", |m| match m {
        ServerToClientMessage::DroppedItems(update) => update
            .upserts
            .iter()
            .find(|(_, item)| item.stack == stack(ItemId::WaterBucket, 1))
            .map(|(_, item)| item.position),
        _ => None,
    });
    assert!(thrown.distance(position) < 2.0, "dropped at {thrown}");
    let start = Instant::now();
    while client
        .world
        .get_block(water)
        .is_some_and(|block| block.id == BlockId::Water && block.level == 0)
    {
        assert!(start.elapsed() < WAIT_TIMEOUT, "the source stayed");
        client.pump();
    }
}

/// The answer of the status port at `addr` to a request carrying `nonce`, asked from a fresh
/// socket, or nothing within 500 ms.
fn ask_status(addr: std::net::SocketAddr, nonce: u64) -> Option<StatusReply> {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket.connect(addr).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_millis(500)))
        .unwrap();
    socket.send(&StatusRequest { nonce }.encode()).unwrap();
    let mut buffer = [0; 64];
    let len = socket.recv(&mut buffer).ok()?;
    StatusReply::decode(&buffer[..len])
}

/// Asks the status port at `addr` until a reply satisfies `done`, and returns that reply.
/// Fails the test after `WAIT_TIMEOUT`.
fn wait_for_status(
    addr: std::net::SocketAddr,
    nonce: u64,
    what: &str,
    done: impl Fn(&StatusReply) -> bool,
) -> StatusReply {
    let start = Instant::now();
    loop {
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "no status reply {what} within {WAIT_TIMEOUT:?}"
        );
        if let Some(reply) = ask_status(addr, nonce).filter(&done) {
            return reply;
        }
    }
}

#[test]
fn the_status_port_counts_the_players_and_ignores_garbage() {
    let server = TestServer::start_dedicated_with_status(WORLD_NAME);
    let status_addr = server.status_addr.unwrap();

    let request = StatusRequest { nonce: 1 }.encode();
    let mut longer = request.to_vec();
    longer.push(0);
    let reply = StatusReply {
        nonce: 1,
        protocol: PROTOCOL_ID,
        players: 0,
        max_players: 64,
        tag: shared::PROTOCOL_VERSION.status_tag(),
    }
    .encode();
    let garbage = UdpSocket::bind("127.0.0.1:0").unwrap();
    garbage.connect(status_addr).unwrap();
    for packet in [
        &b""[..],
        b"hello",
        &[0; 32],
        &request[..31],
        &longer,
        &reply,
    ] {
        garbage.send(packet).unwrap();
    }

    // The garbage queued before this request was read first: its answers would be waiting
    let first = wait_for_status(status_addr, 42, "from the started server", |_| true);
    assert_eq!(first.nonce, 42);
    assert_eq!(first.protocol, PROTOCOL_ID);
    assert_eq!(first.tag, shared::PROTOCOL_VERSION.status_tag());
    assert_eq!(first.players, 0);
    assert_eq!(first.max_players, 64);
    garbage
        .set_read_timeout(Some(Duration::from_millis(300)))
        .unwrap();
    let mut buffer = [0; 64];
    assert!(
        garbage.recv(&mut buffer).is_err(),
        "a malformed status request was answered"
    );

    let mut client = TestClient::connect(server.addr, PLAYER_ID);
    authenticate(&mut client, "player");
    wait_for_status(status_addr, 43, "counting the player", |reply| {
        reply.players == 1
    });
}

/// Waits for the answer of the server to a command.
fn command_answer(client: &mut TestClient, content: &str) {
    let answer = received_chat(client, content);
    assert_eq!(answer.author, "Server");
}

/// The answer to the command `name` written wrong.
fn usage(name: &str) -> String {
    let command = COMMANDS.iter().find(|command| command.name == name);
    format!("Usage: {}", command.unwrap().usage())
}

fn time_set(client: &mut TestClient) -> u64 {
    client.wait_for("TimeSet", |m| match m {
        ServerToClientMessage::TimeSet(tick) => Some(*tick),
        _ => None,
    })
}

#[test]
fn time_set_moves_every_client_to_midnight_or_noon_and_answers_its_author_only() {
    let mut server = TestServer::start(WORLD_NAME);
    let mut alice = TestClient::connect(server.addr, PLAYER_ID);
    authenticate(&mut alice, "alice");
    let mut bob = TestClient::connect(server.addr, PLAYER_ID + 1);
    authenticate(&mut bob, "bob");

    alice.send(chat_message("/time set night"));
    let night = time_set(&mut alice);
    assert_eq!(night % DAY_DURATION_IN_TICKS, MIDNIGHT_IN_DAY);
    assert_eq!(time_set(&mut bob), night);
    command_answer(&mut alice, "Time set to night");

    alice.send(chat_message("/time set day"));
    let day = time_set(&mut alice);
    assert_eq!(day % DAY_DURATION_IN_TICKS, NOON_IN_DAY);
    assert!(day > night, "the clock went back from {night} to {day}");
    assert_eq!(time_set(&mut bob), day);
    command_answer(&mut alice, "Time set to day");

    alice.send(chat_message("/time set teatime"));
    command_answer(&mut alice, &usage("time"));

    // The chat is ordered: once this message arrived, the earlier ones would have too
    alice.send(chat_message("hello bob"));
    received_chat(&mut alice, "hello bob");
    received_chat(&mut bob, "hello bob");
    assert!(
        !bob.inbox
            .iter()
            .any(|m| matches!(m, ServerToClientMessage::ChatMessage(_))),
        "bob received a command or its answer: {:?}",
        bob.inbox
    );

    alice.send(ClientToServerMessage::Exit);
    alice.send_packets();
    server.join_after_exit();
}

fn weather_set(client: &mut TestClient) -> WeatherKind {
    client.wait_for("WeatherSet", |m| match m {
        ServerToClientMessage::WeatherSet(kind) => Some(*kind),
        _ => None,
    })
}

/// Authenticates `client` as `username` and returns the weather the answer carries.
fn join_weather(client: &mut TestClient, username: &str) -> WeatherKind {
    client.wait_connected();
    client.send(auth_request(username));
    client.wait_for("AuthRegisterResponse", |m| match m {
        ServerToClientMessage::AuthRegisterResponse(response) => Some(response.weather),
        _ => None,
    })
}

#[test]
fn weather_set_changes_every_client_and_answers_its_author_only() {
    let mut server = TestServer::start(WORLD_NAME);
    let mut alice = TestClient::connect(server.addr, PLAYER_ID);
    // a new world starts clear
    assert_eq!(join_weather(&mut alice, "alice"), WeatherKind::Clear);
    let mut bob = TestClient::connect(server.addr, PLAYER_ID + 1);
    authenticate(&mut bob, "bob");

    alice.send(chat_message("/weather thunder"));
    assert_eq!(weather_set(&mut alice), WeatherKind::Thunder);
    assert_eq!(weather_set(&mut bob), WeatherKind::Thunder);
    command_answer(&mut alice, "Weather set to thunder");

    alice.send(chat_message("/weather snow"));
    command_answer(&mut alice, &usage("weather"));

    // A player who joins now learns the weather with its answer
    let mut carol = TestClient::connect(server.addr, PLAYER_ID + 2);
    assert_eq!(join_weather(&mut carol, "carol"), WeatherKind::Thunder);

    // The chat is ordered: once this message arrived, the earlier ones would have too
    alice.send(chat_message("hello bob"));
    received_chat(&mut alice, "hello bob");
    received_chat(&mut bob, "hello bob");
    assert!(
        !bob.inbox
            .iter()
            .any(|m| matches!(m, ServerToClientMessage::ChatMessage(_))),
        "bob received a command or its answer: {:?}",
        bob.inbox
    );

    // The weather is still there after a restart
    alice.send(chat_message("/weather rain"));
    assert_eq!(weather_set(&mut alice), WeatherKind::Rain);
    alice.send(ClientToServerMessage::Exit);
    alice.send_packets();
    server.join_after_exit();
    let meta = std::fs::read_to_string(server.world_dir().join("world.ron")).unwrap();
    assert!(meta.contains("kind: Rain"), "{meta}");

    let mut second = TestServer::start_in(server.tmp, WORLD_NAME);
    let mut client = TestClient::connect(second.addr, PLAYER_ID);
    assert_eq!(join_weather(&mut client, "alice"), WeatherKind::Rain);
    client.send(ClientToServerMessage::Exit);
    client.send_packets();
    second.join_after_exit();
}

#[test]
fn a_survival_player_cannot_take_from_the_catalog_or_destroy_its_stack() {
    let mut inventory = Inventory::new();
    inventory.inner.insert(0, stack(ItemId::Dirt, 5));
    let server = start_with_inventory(inventory);
    let mut client = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut client, "crafter");
    let catalog = |item, count, to_inventory| InventoryAction::TakeFromCatalog {
        item,
        count,
        to_inventory,
    };

    // A new player is in Survival: the dirt is picked up, nothing else happens
    let inventory = send_inventory_actions(
        &mut client,
        1,
        vec![
            InventoryAction::LeftClickSlot(0),
            catalog(ItemId::Stone, 64, true),
            InventoryAction::DestroyFloating,
            catalog(ItemId::Dirt, 1, false),
        ],
    );
    let mut expected = Inventory::new();
    expected.floating = Some(stack(ItemId::Dirt, 5));
    assert_eq!(inventory, expected);

    set_game_mode(&mut client, "creative");
    let inventory = send_inventory_actions(
        &mut client,
        2,
        vec![
            InventoryAction::DestroyFloating,
            catalog(ItemId::Stone, 64, true),
            catalog(ItemId::Sand, 3, false),
        ],
    );
    let mut expected = Inventory::new();
    expected.inner.insert(0, stack(ItemId::Stone, 64));
    expected.floating = Some(stack(ItemId::Sand, 3));
    assert_eq!(inventory, expected);
}

#[test]
fn a_survival_player_fills_the_grid() {
    let mut inventory = Inventory::new();
    inventory.inner.insert(3, stack(ItemId::OakLog, 2));
    let server = start_with_inventory(inventory);
    let mut client = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut client, "crafter");
    let planks = shared::world::recipes_for(ItemId::OakPlanks)
        .next()
        .unwrap();

    let inventory = send_inventory_actions(
        &mut client,
        1,
        vec![InventoryAction::FillCraftingGrid {
            recipe: planks.index,
            times: 1,
        }],
    );
    let mut expected = Inventory::new();
    expected.inner.insert(3, stack(ItemId::OakLog, 1));
    expected
        .inner
        .insert(grid_slot(0, 0), stack(ItemId::OakLog, 1));
    assert_eq!(inventory, expected);

    let inventory = send_inventory_actions(&mut client, 2, vec![InventoryAction::TakeCraftResult]);
    expected.inner.remove(&grid_slot(0, 0));
    expected.floating = Some(stack(ItemId::OakPlanks, 4));
    assert_eq!(inventory, expected);
}

#[test]
fn give_adds_the_items_to_the_inventory_of_its_author() {
    let mut inventory = Inventory::new();
    inventory.inner.insert(0, stack(ItemId::Dirt, 5));
    let server = start_with_inventory(inventory);
    let mut client = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut client, "crafter");

    client.send(chat_message("/give emerald 1"));
    command_answer(&mut client, "Unknown item: emerald");
    client.send(chat_message("/give dirt 70"));
    command_answer(&mut client, "Gave 70 Dirt");
    let inventory = send_inventory_actions(&mut client, 1, vec![]);
    let mut expected = Inventory::new();
    expected.inner.insert(0, stack(ItemId::Dirt, 64));
    expected.inner.insert(1, stack(ItemId::Dirt, 11));
    assert_eq!(inventory, expected);

    // What does not fit falls at the feet of the player, a backpack of it at most; the rest
    // is lost, and the answer says so
    let room = (MAX_INVENTORY_SLOTS - 2) * 64;
    let fell = MAX_INVENTORY_SLOTS * 64;
    client.send(chat_message("/give stone 99999"));
    command_answer(
        &mut client,
        &format!(
            "Gave {} Stone, {} did not fit in the inventory",
            room + fell,
            99999 - room - fell
        ),
    );
    let inventory = send_inventory_actions(&mut client, 2, vec![]);
    for slot in 2..MAX_INVENTORY_SLOTS {
        expected.inner.insert(slot, stack(ItemId::Stone, 64));
    }
    assert_eq!(inventory, expected);
}

#[test]
fn tp_takes_the_player_there_and_its_client_is_told() {
    let mut server = TestServer::start(WORLD_NAME);
    let mut client = TestClient::connect(server.addr, PLAYER_ID);
    client.wait_connected();
    client.send(auth_request("traveller"));
    let id = client.id;
    let spawn = client.wait_for("PlayerSpawn for our id", |m| match m {
        ServerToClientMessage::PlayerSpawn(s) if s.id == id => Some(s.data.position),
        _ => None,
    });
    let idle: &[NetworkAction] = &[];
    play(&mut client, 1, &[idle; 10]);

    // the flat world is as high there: the player stands at once
    client.send(chat_message("/tp ~20 ~ ~-30"));
    client.wait_for("the answer to /tp", |m| match m {
        ServerToClientMessage::ChatMessage(message)
            if message.content.starts_with("Teleported to") =>
        {
            Some(())
        }
        _ => None,
    });
    let update = play(&mut client, 11, &[idle; 10]);
    let expected = spawn + Vec3::new(20.0, 0.0, -30.0);
    assert!(
        (update.movement.position - expected).length() < 0.05,
        "{} instead of {expected}",
        update.movement.position
    );

    client.send(ClientToServerMessage::Exit);
    client.send_packets();
    server.join_after_exit();
}

#[test]
fn tp_to_a_player_takes_its_author_where_that_player_stands() {
    let mut server = TestServer::start(WORLD_NAME);
    let mut alice = TestClient::connect(server.addr, PLAYER_ID);
    let spawn = join(&mut alice, "alice");
    let mut bob = TestClient::connect(server.addr, PLAYER_ID + 1);
    join(&mut bob, "bob");
    let idle: &[NetworkAction] = &[];
    play(&mut alice, 1, &[idle; 10]);
    play(&mut bob, 1, &[idle; 10]);

    // alice goes away from the spawn, where bob still is
    alice.send(chat_message("/tp ~20 ~ ~-30"));
    let alice_at = play(&mut alice, 11, &[idle; 10]).movement.position;
    assert!((alice_at - spawn).length() > 10.0, "{alice_at}");

    bob.send(chat_message("/tp nobody"));
    received_chat(&mut bob, "nobody is not online");
    // a name is read in any case
    bob.send(chat_message("/tp ALICE"));
    let bob_at = play(&mut bob, 11, &[idle; 10]).movement.position;
    assert!(
        (bob_at - alice_at).length() < 0.05,
        "{bob_at} instead of {alice_at}"
    );

    for client in [&mut alice, &mut bob] {
        client.send(ClientToServerMessage::Exit);
        client.send_packets();
    }
    server.join_after_exit();
}

#[test]
fn a_survival_player_is_hurt_by_a_fall_dies_of_a_higher_one_and_respawns_at_the_spawn() {
    use shared::players::game_mode::{DeathCause, GameMode, INVULNERABILITY_TICKS, MAX_HEALTH};
    use shared::TICKS_PER_SECOND;

    let mut server = TestServer::start(WORLD_NAME);
    let mut client = TestClient::connect(server.addr, PLAYER_ID);
    client.wait_connected();
    client.send(auth_request("faller"));
    let id = client.id;
    let spawn = client.wait_for("PlayerSpawn for our id", |m| match m {
        ServerToClientMessage::PlayerSpawn(s) if s.id == id => Some(s.data.position),
        _ => None,
    });
    let idle: &[NetworkAction] = &[];
    let fly_up: &[NetworkAction] = &[NetworkAction::JumpOrFlyUp];
    let mut time_ms = 1;
    let mut play_frames = |client: &mut TestClient, frames: Vec<&[NetworkAction]>| {
        let update = play(client, time_ms, &frames);
        time_ms += frames.len() as u64;
        update
    };

    // A new player is in survival, standing on the spawn in full health
    let update = play_frames(&mut client, vec![idle; 10]);
    assert_eq!(update.game_mode, GameMode::Survival);
    assert_eq!(update.health, MAX_HEALTH);
    assert!((update.movement.position - spawn).length() < 0.05);
    let ground = update.movement.position.y;

    // 10 blocks up: a flight of 20 blocks/s takes 5 frames of 100 ms. A survival player
    // cannot fly: it has to be in creative
    let mut toggle_and_fly = vec![&[NetworkAction::ToggleFlyMode][..]];
    toggle_and_fly.extend([fly_up; 5]);
    let update = play_frames(&mut client, toggle_and_fly.clone());
    assert!(!update.movement.is_flying, "flew in survival");
    // It only jumped: let it land
    let update = play_frames(&mut client, vec![idle; 20]);
    assert!((update.movement.position.y - ground).abs() < 0.05);
    set_game_mode(&mut client, "creative");
    let update = play_frames(&mut client, toggle_and_fly);
    assert!(update.movement.is_flying);
    assert!((update.movement.position.y - ground - 10.0).abs() < 0.05);

    // Back in survival, it falls and lands 10 blocks below: 7 points of health
    set_game_mode(&mut client, "survival");
    let update = play_frames(&mut client, vec![idle; 30]);
    assert!(update.movement.on_ground && !update.movement.is_flying);
    // The health may have grown back by a point meanwhile
    assert!(
        (MAX_HEALTH - 7..=MAX_HEALTH - 6).contains(&update.health),
        "health {}",
        update.health
    );
    assert_eq!(update.death_cause, None);
    // The frames go in bursts: a second fall would land within the invulnerability of the first
    let invulnerability = INVULNERABILITY_TICKS as u64 * 1000 / TICKS_PER_SECOND;
    thread::sleep(Duration::from_millis(2 * invulnerability));

    // 30 blocks kill it
    set_game_mode(&mut client, "creative");
    let mut flight = vec![&[NetworkAction::ToggleFlyMode][..]];
    flight.extend([fly_up; 15]);
    play_frames(&mut client, flight);
    set_game_mode(&mut client, "survival");
    let update = play_frames(&mut client, vec![idle; 40]);
    assert_eq!(update.health, 0);
    assert_eq!(update.death_cause, Some(DeathCause::Fall));
    let died_at = update.movement.position;

    // A dead player does not move, and the health it gets back waits for its respawn
    let update = play_frames(&mut client, vec![&[NetworkAction::MoveForward][..]; 10]);
    assert_eq!(update.movement.position, died_at);
    assert_eq!(update.health, 0);

    client.send(ClientToServerMessage::Respawn);
    let respawned = client.wait_for_player("PlayerUpdate after the respawn", |m| match m {
        u if u.id == id && u.health > 0 => Some(u.clone()),
        _ => None,
    });
    assert_eq!(respawned.health, MAX_HEALTH);
    assert_eq!(respawned.death_cause, None);
    assert_eq!(respawned.movement.position, spawn);

    // A living player asking again stays where it is
    let update = play_frames(&mut client, vec![&[NetworkAction::MoveForward][..]; 5]);
    client.send(ClientToServerMessage::Respawn);
    let after = play_frames(&mut client, vec![idle; 1]);
    let (after, before) = (after.movement.position, update.movement.position);
    assert_eq!((after.x, after.z), (before.x, before.z));

    client.send(ClientToServerMessage::Exit);
    client.send_packets();
    server.join_after_exit();
}

/// A command of the probe's mod that builds a stone wall 4 wide and 4 high, facing +Z, 6 blocks
/// north of its author, from 2 blocks above its centre.
const WALL: &str = "/probe fill -2 2 -6 1 5 -6 stone";

/// Puts the probe's mod in the assets of the game folder `tmp`, which `TestServer` then runs.
fn with_probe(tmp: &tempfile::TempDir) {
    let content = tmp.path().join("assets").join("content");
    // the folder of the base game, which the packs are found beside; its content is not read
    std::fs::create_dir_all(content.join("rustcraft")).unwrap();
    server::mods::testing::copy_mod("probe", &content);
}

/// The portals of the next `PortalUpdates` the client receives.
fn portal_updates(client: &mut TestClient) -> Vec<Portal> {
    client.wait_for("PortalUpdates", |m| match m {
        ServerToClientMessage::PortalUpdates(portals) => Some(portals.clone()),
        _ => None,
    })
}

#[test]
fn a_portal_reaches_every_player_and_goes_with_its_owner() {
    let tmp = tempfile::tempdir().unwrap();
    with_probe(&tmp);
    // alice runs /probe and /give, an operator's commands
    std::fs::write(tmp.path().join(server::OPS_FILE), r#"["alice"]"#).unwrap();
    let server = TestServer::start_with(tmp, WORLD_NAME, false);

    // A joining player is told the portals of the world: none yet
    let mut alice = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut alice, "alice");
    assert_eq!(portal_updates(&mut alice), []);
    let (landed, _) = land_and_aim_down(&mut alice);
    alice.send(chat_message(WALL));
    command_answer(&mut alice, "ok");
    alice.send(chat_message("/give portal_gun 1"));
    command_answer(&mut alice, "Gave 1 PortalGun");

    let position = landed.translation;
    let aimed = position.floor().as_ivec3() + IVec3::new(0, 3, -6);
    let start = Instant::now();
    while alice.world.get_block(aimed).is_none() {
        assert!(start.elapsed() < WAIT_TIMEOUT, "the wall never arrived");
        alice.pump();
    }
    let camera = Transform::from_translation(position + Vec3::Y * 0.8)
        .looking_at(aimed.as_vec3() + Vec3::new(0.5, 0.5, 1.0), Vec3::Y);
    alice.send(ClientToServerMessage::PlayerInputs(vec![
        PlayerFrameInput {
            time_ms: 41,
            delta_ms: 16,
            inputs: [NetworkAction::LeftClick].into(),
            camera,
            ..Default::default()
        },
    ]));
    let portals = portal_updates(&mut alice);
    assert_eq!(portals.len(), 1, "{portals:?}");
    let blue = portals[0];
    assert_eq!((blue.owner, blue.color), (PLAYER_ID, PortalColor::Blue));
    assert_eq!(blue.face, FaceDirection::PlusZ);
    assert!(blue.cells().any(|cell| cell == aimed));

    // Another player joining is told of it, and sees it go when its owner leaves
    let mut bob = TestClient::connect(server.addr, PLAYER_ID + 1);
    join(&mut bob, "bob");
    assert_eq!(portal_updates(&mut bob), [blue]);
    alice.send(ClientToServerMessage::Exit);
    alice.send_packets();
    assert_eq!(portal_updates(&mut bob), []);
}

#[test]
fn a_shot_reaches_every_other_player_before_its_portal() {
    let tmp = tempfile::tempdir().unwrap();
    with_probe(&tmp);
    // alice runs /probe and /give, an operator's commands
    std::fs::write(tmp.path().join(server::OPS_FILE), r#"["alice"]"#).unwrap();
    let server = TestServer::start_with(tmp, WORLD_NAME, false);
    let mut alice = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut alice, "alice");
    assert_eq!(portal_updates(&mut alice), []);
    let (landed, _) = land_and_aim_down(&mut alice);
    alice.send(chat_message(WALL));
    command_answer(&mut alice, "ok");
    alice.send(chat_message("/give portal_gun 1"));
    command_answer(&mut alice, "Gave 1 PortalGun");
    let position = landed.translation;
    let aimed = position.floor().as_ivec3() + IVec3::new(0, 3, -6);
    let start = Instant::now();
    while alice.world.get_block(aimed).is_none() {
        assert!(start.elapsed() < WAIT_TIMEOUT, "the wall never arrived");
        alice.pump();
    }
    let mut bob = TestClient::connect(server.addr, PLAYER_ID + 1);
    join(&mut bob, "bob");
    assert_eq!(portal_updates(&mut bob), []);
    step_aside(&mut bob);

    let eye = position + Vec3::Y * 0.8;
    let camera = Transform::from_translation(eye)
        .looking_at(aimed.as_vec3() + Vec3::new(0.5, 0.5, 1.0), Vec3::Y);
    let shoot = |time_ms, button, camera| {
        ClientToServerMessage::PlayerInputs(vec![PlayerFrameInput {
            time_ms,
            delta_ms: 16,
            inputs: [button].into(),
            camera,
            ..Default::default()
        }])
    };
    alice.send(shoot(41, NetworkAction::LeftClick, camera));
    // The shooter predicted its own shot, and is only told of the portal
    let blue = portal_updates(&mut alice);
    assert_eq!(blue.len(), 1, "{blue:?}");
    // Bob hears of the shot first, then of its portal
    let first = bob.wait_for("the shot or its portal", |m| match m {
        ServerToClientMessage::PortalShot { .. } | ServerToClientMessage::PortalUpdates(_) => {
            Some(m.clone())
        }
        _ => None,
    });
    let ServerToClientMessage::PortalShot {
        shooter,
        from,
        to,
        color,
        placed,
    } = first
    else {
        panic!("the portal came before its shot: {first:?}");
    };
    assert_eq!(
        (shooter, color, placed),
        (PLAYER_ID, PortalColor::Blue, true)
    );
    assert_eq!(from, eye);
    assert!((to.z - (aimed.z + 1) as f32).abs() < 1e-4, "{to}");
    assert_eq!(portal_updates(&mut bob), blue);
    sync_with_server(&mut alice, 42);
    assert!(
        !alice
            .inbox
            .iter()
            .any(|m| matches!(m, ServerToClientMessage::PortalShot { .. })),
        "the shooter was told of its own shot"
    );

    // A shot at the sky flies too, and places nothing
    let up = Transform::from_translation(eye).looking_to(Vec3::Y, Vec3::Z);
    alice.send(shoot(43, NetworkAction::RightClick, up));
    sync_with_server(&mut alice, 44);
    let refused = bob.wait_for("the refused shot", |m| match m {
        ServerToClientMessage::PortalShot { color, placed, .. } => Some((*color, *placed)),
        _ => None,
    });
    assert_eq!(refused, (PortalColor::Orange, false));

    // A shot from a camera far from alice's eyes, or nowhere, is not told: the camera comes
    // from the network. Bob is told of the next honest one
    let far =
        Transform::from_translation(eye + Vec3::new(0.0, 1.0e6, 0.0)).looking_to(Vec3::Y, Vec3::Z);
    alice.send(shoot(45, NetworkAction::LeftClick, far));
    let nowhere = Transform::from_translation(Vec3::NAN).looking_to(Vec3::Y, Vec3::Z);
    alice.send(shoot(46, NetworkAction::RightClick, nowhere));
    alice.send(shoot(47, NetworkAction::LeftClick, up));
    sync_with_server(&mut alice, 48);
    let told = bob.wait_for("the honest shot", |m| match m {
        ServerToClientMessage::PortalShot { from, color, .. } => Some((*from, *color)),
        _ => None,
    });
    assert_eq!(told, (eye, PortalColor::Blue));
}

/// Pumps until the server tells the client why it is dismissed, then until it disconnects it.
fn dismissed(client: &mut TestClient) -> String {
    let reason = client.wait_for("Dismissed", |m| match m {
        ServerToClientMessage::Dismissed(reason) => Some(reason.clone()),
        _ => None,
    });
    let start = Instant::now();
    while !client.client.is_disconnected() {
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "the dismissed client was not disconnected within {WAIT_TIMEOUT:?}"
        );
        client.pump();
    }
    reason
}

/// Connects a client that asks to join as `username`, and returns why it was refused.
fn refused(server: &TestServer, client_id: u64, username: &str) -> String {
    let mut client = TestClient::connect(server.addr, client_id);
    client.wait_connected();
    client.send(auth_request(username));
    let reason = dismissed(&mut client);
    assert!(
        !client
            .inbox
            .iter()
            .any(|m| matches!(m, ServerToClientMessage::AuthRegisterResponse(_))),
        "{username} was let in"
    );
    reason
}

#[test]
fn on_a_dedicated_server_only_an_operator_may_give_and_make_operators() {
    let server = TestServer::start_dedicated_with_ops(WORLD_NAME, r#"["Alice"]"#);
    let mut alice = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut alice, "alice");
    let mut bob = TestClient::connect(server.addr, PLAYER_ID + 1);
    join(&mut bob, "bob");

    bob.send(chat_message("/give dirt 1"));
    command_answer(&mut bob, "You must be an operator to use /give");
    bob.send(chat_message("/gamemode creative"));
    command_answer(&mut bob, "You must be an operator to use /gamemode");
    bob.send(chat_message("/op bob"));
    command_answer(&mut bob, "You must be an operator to use /op");
    // an unknown command is still unknown, and /list is everyone's
    bob.send(chat_message("/fly"));
    command_answer(&mut bob, "Unknown command: /fly");
    bob.send(chat_message("/list"));
    command_answer(&mut bob, "2 players online: alice, bob");

    alice.send(chat_message("/give dirt 1"));
    command_answer(&mut alice, "Gave 1 Dirt");
    alice.send(chat_message("/op bob"));
    command_answer(&mut alice, "Made bob an operator");
    bob.send(chat_message("/give dirt 2"));
    command_answer(&mut bob, "Gave 2 Dirt");
    let ops = std::fs::read_to_string(server.tmp.path().join(server::OPS_FILE)).unwrap();
    assert!(ops.contains("\"bob\""), "{ops}");

    alice.send(chat_message("/deop bob"));
    command_answer(&mut alice, "bob is no longer an operator");
    bob.send(chat_message("/time set day"));
    command_answer(&mut bob, "You must be an operator to use /time");
}

/// The text of the line `chat.system.<key>` of the server with the arguments `args`.
fn system_line(key: &str, args: &[&str]) -> LangText {
    LangText {
        key: format!("chat.system.{key}"),
        args: args.iter().map(|arg| arg.to_string()).collect(),
    }
}

fn is_line(message: &ServerToClientMessage, line: &LangText) -> bool {
    matches!(message, ServerToClientMessage::SystemChat(text) if text == line)
}

fn received_system_line(client: &mut TestClient, key: &str, args: &[&str]) {
    let line = system_line(key, args);
    client.wait_for(&format!("{line:?}"), |m| is_line(m, &line).then_some(()));
}

fn has_system_line(client: &TestClient, key: &str, args: &[&str]) -> bool {
    let line = system_line(key, args);
    client.inbox.iter().any(|m| is_line(m, &line))
}

/// Has `from` say `content` and waits for both to read it: every message sent to `client`
/// before is in its inbox then.
fn sync_chat(from: &mut TestClient, client: &mut TestClient, content: &str) {
    from.send(chat_message(content));
    received_chat(from, content);
    received_chat(client, content);
}

#[test]
fn every_player_is_told_in_the_chat_who_joins_and_who_leaves() {
    let server = TestServer::start_dedicated(WORLD_NAME);
    let mut alice = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut alice, "alice");
    received_system_line(&mut alice, "joined", &["alice"]);
    let mut bob = TestClient::connect(server.addr, PLAYER_ID + 1);
    join(&mut bob, "bob");
    received_system_line(&mut alice, "joined", &["bob"]);
    received_system_line(&mut bob, "joined", &["bob"]);
    // a line of the server is not a message of the chat: a newcomer is not told who came before
    assert!(!has_system_line(&bob, "joined", &["alice"]));

    // leaving with `Exit`, or the connection gone
    bob.send(ClientToServerMessage::Exit);
    bob.send_packets();
    received_system_line(&mut alice, "left", &["bob"]);
    let bob_id = bob.id;
    alice.wait_for("bob gone", |m| match m {
        ServerToClientMessage::PlayerLeft(id) if *id == bob_id => Some(()),
        _ => None,
    });
    let mut carol = TestClient::connect(server.addr, PLAYER_ID + 2);
    join(&mut carol, "carol");
    received_system_line(&mut alice, "joined", &["carol"]);
    let carol_id = carol.id;
    alice.wait_for("the spawn of carol", |m| match m {
        ServerToClientMessage::PlayerSpawn(spawn) if spawn.id == carol_id => Some(()),
        _ => None,
    });
    carol.transport.disconnect();
    received_system_line(&mut alice, "left", &["carol"]);
    // a player whose connection goes away, without `Exit`, is taken out of the world of the
    // players still there
    alice.wait_for("carol gone", |m| match m {
        ServerToClientMessage::PlayerLeft(id) if *id == carol_id => Some(()),
        _ => None,
    });
    assert!(
        !alice
            .inbox
            .iter()
            .any(|m| matches!(m, ServerToClientMessage::PlayerLeft(id) if *id == alice.id)),
        "alice is still there"
    );
}

#[test]
fn the_chat_tells_who_was_made_an_operator_and_who_was_kicked_and_why() {
    let server = TestServer::start_dedicated_with_ops(WORLD_NAME, r#"["alice", "dave"]"#);
    let mut alice = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut alice, "alice");
    let mut dave = TestClient::connect(server.addr, PLAYER_ID + 1);
    join(&mut dave, "dave");
    let mut bob = TestClient::connect(server.addr, PLAYER_ID + 2);
    join(&mut bob, "bob");
    let mut carol = TestClient::connect(server.addr, PLAYER_ID + 3);
    join(&mut carol, "carol");

    alice.send(chat_message("/op BOB"));
    command_answer(&mut alice, "Made BOB an operator");
    received_system_line(&mut bob, "op_you", &[]);
    // the other operators are told, under the name the player has
    received_system_line(&mut dave, "op", &["alice", "bob"]);
    sync_chat(&mut alice, &mut carol, "op done");
    assert!(!has_system_line(&carol, "op", &["alice", "bob"]));
    assert!(!has_system_line(&alice, "op", &["alice", "bob"]));

    // what an operator's command did is told to the other operators, not to the players
    alice.send(chat_message("/time set night"));
    command_answer(&mut alice, "Time set to night");
    received_system_line(&mut dave, "feedback", &["alice", "Time set to night"]);
    received_system_line(&mut bob, "feedback", &["alice", "Time set to night"]);
    sync_chat(&mut alice, &mut carol, "time done");
    assert!(!has_system_line(
        &carol,
        "feedback",
        &["alice", "Time set to night"]
    ));

    // the name is the player's whatever its case, and the reason is kept as typed
    alice.send(chat_message("/kick CAROL  too   loud"));
    command_answer(&mut alice, "Kicked CAROL");
    for client in [&mut dave, &mut bob] {
        received_system_line(client, "kicked_reason", &["alice", "carol", "too   loud"]);
    }
    assert_eq!(
        dismissed(&mut carol),
        "You were kicked from the server: too   loud"
    );
    // its departure was said already
    let carol_id = carol.id;
    bob.wait_for("carol gone", |m| match m {
        ServerToClientMessage::PlayerLeft(id) if *id == carol_id => Some(()),
        _ => None,
    });
    sync_chat(&mut alice, &mut bob, "kick done");
    assert!(!has_system_line(&bob, "left", &["carol"]));
    alice.send(chat_message("/kick carol"));
    command_answer(&mut alice, "No player named carol is online");

    alice.send(chat_message("/deop bob"));
    command_answer(&mut alice, "bob is no longer an operator");
    received_system_line(&mut bob, "deop_you", &[]);
    received_system_line(&mut dave, "deop", &["alice", "bob"]);

    // a kick is no ban
    let mut back = TestClient::connect(server.addr, PLAYER_ID + 4);
    join(&mut back, "carol");
}

#[test]
fn a_dismissed_operator_is_no_longer_listened_to_and_its_name_may_hold_spaces() {
    let server = TestServer::start_dedicated_with_ops(WORLD_NAME, r#"["alice", "bad guy"]"#);
    let mut alice = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut alice, "alice");
    let mut bad = TestClient::connect(server.addr, PLAYER_ID + 1);
    join(&mut bad, "Bad Guy");

    alice.send(chat_message(r#"/ban "bad guy" griefing"#));
    command_answer(&mut alice, "Banned bad guy");
    bad.send(chat_message(r#"/pardon "bad guy""#));
    dismissed(&mut bad);
    assert_eq!(
        refused(&server, PLAYER_ID + 2, "bad guy"),
        "You are banned from this server: griefing"
    );
}

#[test]
fn a_name_in_use_is_refused_whatever_its_case() {
    let server = TestServer::start_dedicated_with_ops(WORLD_NAME, r#"["alice"]"#);
    let mut alice = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut alice, "alice");
    let mut other = TestClient::connect(server.addr, PLAYER_ID + 1);
    other.wait_connected();
    other.send(auth_request("ALICE"));
    let start = Instant::now();
    while !other.client.is_disconnected() {
        assert!(start.elapsed() < WAIT_TIMEOUT, "ALICE was not refused");
        other.pump();
    }
    assert!(!other
        .inbox
        .iter()
        .any(|m| matches!(m, ServerToClientMessage::AuthRegisterResponse(_))));
}

#[test]
fn a_banned_player_is_refused_with_the_reason_until_pardoned() {
    let server = TestServer::start_dedicated_with_ops(WORLD_NAME, r#"["alice"]"#);
    let mut alice = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut alice, "alice");
    let mut bob = TestClient::connect(server.addr, PLAYER_ID + 1);
    join(&mut bob, "bob");

    alice.send(chat_message("/ban bob griefing"));
    command_answer(&mut alice, "Banned bob");
    assert_eq!(
        dismissed(&mut bob),
        "You are banned from this server: griefing"
    );
    assert_eq!(
        refused(&server, PLAYER_ID + 2, "BOB"),
        "You are banned from this server: griefing"
    );
    let banned = std::fs::read_to_string(server.tmp.path().join(server::BANNED_FILE)).unwrap();
    assert!(banned.contains("griefing"), "{banned}");

    alice.send(chat_message("/pardon bob"));
    command_answer(&mut alice, "Pardoned bob");
    let mut back = TestClient::connect(server.addr, PLAYER_ID + 3);
    join(&mut back, "bob");
}

#[test]
fn with_the_whitelist_on_only_the_players_on_it_and_the_operators_join() {
    let server = TestServer::start_dedicated_with_ops(WORLD_NAME, r#"["alice"]"#);
    let mut alice = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut alice, "alice");

    alice.send(chat_message("/whitelist on"));
    command_answer(&mut alice, "The whitelist is on");
    assert_eq!(
        refused(&server, PLAYER_ID + 1, "carol"),
        "You are not on the whitelist of this server."
    );

    alice.send(chat_message("/whitelist add carol"));
    command_answer(&mut alice, "Added carol to the whitelist");
    let mut carol = TestClient::connect(server.addr, PLAYER_ID + 2);
    join(&mut carol, "carol");
    let whitelist =
        std::fs::read_to_string(server.tmp.path().join(server::WHITELIST_FILE)).unwrap();
    assert!(whitelist.contains("carol"), "{whitelist}");
}

#[test]
fn a_solo_player_is_an_operator_without_any_list() {
    let mut server = TestServer::start(WORLD_NAME);
    let mut client = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut client, "solo");
    client.send(chat_message("/give dirt 1"));
    command_answer(&mut client, "Gave 1 Dirt");
    assert!(!server.tmp.path().join(server::OPS_FILE).exists());
    client.send(ClientToServerMessage::Exit);
    client.send_packets();
    server.join_after_exit();
}

/// The saved player of the world of `tmp`.
fn saved_player(tmp: &tempfile::TempDir) -> Player {
    let file = tmp.path().join("saves").join(WORLD_NAME);
    let file = file.join("players").join(format!("{PLAYER_ID}.ron"));
    ron::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
}

/// Stops `server` from `client`, and starts it again with its player changed by `edit`.
fn restart_with(
    mut server: TestServer,
    client: &mut TestClient,
    edit: impl FnOnce(&mut Player),
) -> (TestServer, TestClient) {
    client.send(ClientToServerMessage::Exit);
    client.send_packets();
    server.join_after_exit();
    let mut player = saved_player(&server.tmp);
    edit(&mut player);
    let file = server.tmp.path().join("saves").join(WORLD_NAME);
    let file = file.join("players").join(format!("{PLAYER_ID}.ron"));
    std::fs::write(file, ron::ser::to_string(&player).unwrap()).unwrap();
    let TestServer { tmp, .. } = server;
    let server = TestServer::start_in(tmp, WORLD_NAME);
    let mut client = TestClient::connect(server.addr, PLAYER_ID);
    client.wait_connected();
    join(&mut client, "crafter");
    (server, client)
}

/// Every mob the client was told of, as last told, but those removed.
fn known_mobs(client: &TestClient) -> HashMap<MobId, ServerMob> {
    let mut mobs = HashMap::new();
    for message in &client.inbox {
        match message {
            ServerToClientMessage::WorldUpdate(update) => {
                mobs.extend(update.mobs.iter().map(|(id, mob)| (*id, mob.clone())));
            }
            ServerToClientMessage::MobUpdate(update) => {
                mobs.insert(update.id, update.mob.clone());
            }
            ServerToClientMessage::MobRemoved(id, _)
            | ServerToClientMessage::MobSlain(id)
            | ServerToClientMessage::MobOutOfView(id) => {
                mobs.remove(id);
            }
            _ => {}
        }
    }
    mobs
}

/// From a new world to the credits, through the network, the moves from a place to the next made
/// in the save: craft, dress, trade, enchant, beat the Ember Mother, reload.
#[test]
#[ignore = "a minute: cargo test -p server --test it -- --ignored session::"]
fn a_world_is_played_from_its_first_tool_to_the_credits_and_reloaded() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("saves").join(WORLD_NAME);
    std::fs::create_dir_all(&dir).unwrap();
    let meta = format!(
        "(format_version: 5, name: \"{WORLD_NAME}\", seed: ({FLAT_SPAWN_SEED}), time: 15000, \
         mobs: {{}}, generation: (preset: Default, villages: true, dungeons: true, deep: true))"
    );
    std::fs::write(dir.join("world.ron"), meta).unwrap();
    let server = TestServer::start_in(tmp, WORLD_NAME);
    let mut client = TestClient::connect(server.addr, PLAYER_ID);
    join(&mut client, "crafter");
    for give in [
        "oak_log 2",
        "diamond_chestplate 1",
        "diamond_helmet 1",
        "diamond_leggings 1",
        "diamond_boots 1",
        "bow 1",
        "arrow 64",
        "rye 24",
        "engraving_table 1",
    ] {
        client.send(chat_message(&format!("/give {give}")));
    }
    sync_with_server(&mut client, 1);
    // Planks of a log, then the armour on
    let inventory = send_inventory_actions(
        &mut client,
        2,
        vec![
            InventoryAction::LeftClickSlot(0),
            InventoryAction::RightClickSlot(grid_slot(0, 0)),
            InventoryAction::CraftAll,
            InventoryAction::Close,
            InventoryAction::QuickMoveSlot(1),
            InventoryAction::QuickMoveSlot(2),
            InventoryAction::QuickMoveSlot(3),
            InventoryAction::QuickMoveSlot(4),
        ],
    );
    assert_eq!(inventory.worn().0.iter().flatten().count(), 4);
    assert!(inventory
        .inner
        .values()
        .any(|s| s.item_id == ItemId::OakPlanks));

    // The bow enchanted at the table, put down ahead
    let (server, mut client) = restart_with(server, &mut client, |player| {
        player.experience.level = 40;
    });
    let (down, _) = land_and_aim_down(&mut client);
    let camera = down.looking_to(Vec3::new(1.0, -1.0, 0.0), Vec3::Y);
    let hit = raycast::raycast(
        &client.world,
        &camera,
        &camera.translation,
        Default::default(),
    );
    let table = hit.unwrap().position + IVec3::Y;
    let inventory = saved_player(&server.tmp).inventory;
    let slot_of = |item_id| {
        let slots = &inventory.inner;
        let found = slots.iter().find(|(_, stack)| stack.item_id == item_id);
        *found.unwrap().0
    };
    let bow = slot_of(ItemId::Bow);
    client.send(ClientToServerMessage::PlayerInputs(vec![
        PlayerFrameInput {
            time_ms: 100,
            delta_ms: 16,
            inputs: [NetworkAction::RightClick].into_iter().collect(),
            camera,
            hotbar_slot: slot_of(ItemId::EngravingTable),
            ..Default::default()
        },
    ]));
    let inventory = send_inventory_actions(
        &mut client,
        101,
        vec![
            InventoryAction::OpenEngravingTable(table),
            InventoryAction::QuickMoveSlot(bow),
            InventoryAction::Enchant(Enchantment::BowPower),
            InventoryAction::Enchant(Enchantment::BowPower),
            InventoryAction::Enchant(Enchantment::BowPower),
            InventoryAction::Close,
        ],
    );
    let enchanted = inventory.inner.values().find(|s| s.is_enchanted()).unwrap();
    assert_eq!(enchanted.bonus_arrow_damage(), 3);

    // The village: where, then by its farmer
    client.send(chat_message("/locate village"));
    let answer = client.wait_for("the village", |m| match m {
        ServerToClientMessage::ChatMessage(m) if m.content.starts_with("The nearest village") => {
            Some(m.content.clone())
        }
        _ => None,
    });
    let numbers: Vec<f32> = answer
        .split(|c: char| !(c.is_ascii_digit() || c == '-'))
        .filter_map(|word| word.parse().ok())
        .collect();
    let (x, z) = (numbers[0], numbers[1]);
    let (server, mut client) = restart_with(server, &mut client, |player| {
        player.position = Vec3::new(x, 85.0, z);
        player.game_mode = GameMode::Creative;
        player.is_flying = true;
    });
    let start = Instant::now();
    let farmer = loop {
        assert!(start.elapsed() < 6 * WAIT_TIMEOUT, "no farmer");
        let farmers = known_mobs(&client);
        if let Some((id, mob)) = farmers.iter().find(|(_, m)| m.kind == MobKind::Farmer) {
            break (*id, mob.position);
        }
        client.send(inputs_at(1 + start.elapsed().as_millis() as u64));
        client.pump();
    };
    let (server, mut client) = restart_with(server, &mut client, |player| {
        player.position = farmer.1 + Vec3::new(1.2, 0.2, 0.0);
        player.game_mode = GameMode::Survival;
        player.is_flying = false;
    });
    let start = Instant::now();
    let mut opened = None;
    while opened.is_none() {
        assert!(start.elapsed() < 3 * WAIT_TIMEOUT, "no trade");
        let time_ms = 1 + start.elapsed().as_millis() as u64;
        let me = player_position(&client).unwrap_or(farmer.1 + Vec3::X);
        let eye = me + Vec3::Y * 0.6;
        let at = known_mobs(&client)
            .get(&farmer.0)
            .map_or(farmer.1, |mob| mob.position);
        let held = (start.elapsed().as_millis() / 100).is_multiple_of(2);
        client.send(ClientToServerMessage::PlayerInputs(vec![
            PlayerFrameInput {
                time_ms,
                delta_ms: 5,
                inputs: held
                    .then_some(NetworkAction::RightClick)
                    .into_iter()
                    .collect(),
                camera: Transform::from_translation(eye).looking_at(at, Vec3::Y),
                hotbar_slot: 8,
                ..Default::default()
            },
        ]));
        client.pump();
        opened = client.inbox.iter().find_map(|m| match m {
            ServerToClientMessage::TradeUpdate(Some(view)) => Some(view.clone()),
            _ => None,
        });
    }
    let view = opened.unwrap();
    client.send(ClientToServerMessage::Trade {
        mob: view.mob,
        offer: 0,
    });
    client.wait_for_player("the coin", |m| match m {
        u if u.id == PLAYER_ID => u
            .inventory
            .as_ref()
            .filter(|i| i.inner.values().any(|s| s.item_id == ItemId::Coin))
            .map(|_| ()),
        _ => None,
    });
    client.send(ClientToServerMessage::EndTrade);

    // The lair
    let heart = lair::heart(lair::centre(
        FLAT_SPAWN_SEED,
        &TerrainNoises::new(FLAT_SPAWN_SEED),
        shared::world::WorldGenSettings::default().underground(),
    ));
    let stand = heart + Vec3::new(0.0, 0.95, 18.0);
    let (server, mut client) = restart_with(server, &mut client, |player| {
        assert!(player.progress.has(Achievement::Trade));
        assert!(player.progress.has(Achievement::FullSuit));
        player.position = stand;
        assert!(player.progress.has(Achievement::Enchantment));
        assert_eq!(player.experience.level, 24);
        player.health = 5000;
    });
    let bow = saved_player(&server.tmp)
        .inventory
        .inner
        .iter()
        .find(|(_, s)| s.item_id == ItemId::Bow)
        .map(|(slot, _)| *slot)
        .unwrap();
    let start = Instant::now();
    let mut time_ms = 1;
    let mut won = false;
    while !won {
        assert!(start.elapsed() < 12 * WAIT_TIMEOUT, "she is not beaten");
        let mother = known_mobs(&client)
            .into_values()
            .find(|m| m.kind == MobKind::EmberMother)
            .map_or(heart, |m| m.position);
        let me = player_position(&client).unwrap_or(stand);
        let eye = me + Vec3::Y * 0.6;
        // Over it, for the fall of the arrow
        let aim = mother + Vec3::Y * 0.02 * eye.distance_squared(mother) / 2.0;
        for step in 0..12 {
            let drawing = step < 11;
            client.send(ClientToServerMessage::PlayerInputs(vec![
                PlayerFrameInput {
                    time_ms,
                    delta_ms: 100,
                    inputs: drawing
                        .then_some(NetworkAction::RightClick)
                        .into_iter()
                        .collect(),
                    camera: Transform::from_translation(eye).looking_at(aim, Vec3::Y),
                    hotbar_slot: bow,
                    ..Default::default()
                },
            ]));
            time_ms += 1;
            let sent = Instant::now();
            while sent.elapsed() < Duration::from_millis(40) {
                client.pump();
            }
        }
        won = client
            .inbox
            .iter()
            .any(|m| matches!(m, ServerToClientMessage::Victory));
    }
    sync_with_server(&mut client, time_ms + 1);
    let (_server, mut client) = restart_with(server, &mut client, |player| {
        assert!(player.progress.has(Achievement::Boss));
        assert!(player.progress.has(Achievement::Lair));
        assert!(player.experience.level >= 24);
        assert!(!player.is_dead());
        assert!(player
            .inventory
            .inner
            .values()
            .any(|s| s.is_enchanted() && s.item_type.wear() > Some(0)));
    });
    // Beaten for good
    for time_ms in 1..60 {
        sync_with_server(&mut client, time_ms);
    }
    assert!(known_mobs(&client)
        .values()
        .all(|mob| mob.kind != MobKind::EmberMother));
    let meta = std::fs::read_to_string(_server.world_dir().join("world.ron")).unwrap();
    assert!(meta.contains("boss_defeated: true"), "{meta}");
}

/// Where the server last said the player of `client` is.
fn player_position(client: &TestClient) -> Option<Vec3> {
    client
        .players
        .latest(client.id)
        .filter(|u| u.tick > 0)
        .map(|u| u.movement.position)
}

/// A hub of the tests: its key, and the device of an account it signs certificates for.
struct TestHub {
    key: SigningKey,
    device: SigningKey,
    certificate: Certificate,
    trust: HubTrust,
}

const TEST_HUB: &str = "https://hub.test";
/// The address the players of the hub servers of the tests join them at.
const PUBLIC_ADDRESS: &str = "play.test:8000";

fn random_key() -> SigningKey {
    SigningKey::from_bytes(&rand::random())
}

impl TestHub {
    fn new() -> Self {
        let key = random_key();
        let device = random_key();
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let certificate = Certificate {
            version: CERTIFICATE_VERSION,
            hub: TEST_HUB.into(),
            id: Uuid::from_u128(rand::random()),
            account: Uuid::from_u128(rand::random()),
            name: "Alex".into(),
            device_key: device.verifying_key().to_bytes(),
            issued_at: now - 60,
            expires_at: now + CERTIFICATE_LIFETIME_SECS,
            hub_key_id: 1,
        };
        let trust = HubTrust {
            url: TEST_HUB.into(),
            addresses: vec![PUBLIC_ADDRESS.into()],
            keys: vec![(1, key.verifying_key())],
            revoked: Default::default(),
        };
        Self {
            key,
            device,
            certificate,
            trust,
        }
    }

    fn player_id(&self) -> u64 {
        player_id(&self.certificate.account)
    }

    /// The proof of its certificate for this challenge, at `PUBLIC_ADDRESS`.
    fn proof(&self, nonce: &[u8; 32], server_key: &[u8; 32]) -> JoinProof {
        proof_of(
            &self.certificate,
            &self.key,
            &self.device,
            nonce,
            server_key,
            PUBLIC_ADDRESS,
        )
    }
}

/// What the server asks a client as it connects: its nonce, its key and its hub.
fn challenge(client: &mut TestClient) -> ([u8; 32], [u8; 32], Option<String>) {
    client.wait_connected();
    client.wait_for("AuthChallenge", |m| match m {
        ServerToClientMessage::AuthChallenge {
            nonce,
            server_key,
            hub,
        } => Some((*nonce, *server_key, hub.clone())),
        _ => None,
    })
}

/// A request to join as `username` with `proof`.
fn request_with(username: &str, proof: Option<JoinProof>) -> ClientToServerMessage {
    AuthRegisterRequest {
        username: username.to_string(),
        render_distance: 2,
        skin: Default::default(),
        proof,
        chunk_cache: false,
    }
    .into()
}

/// The proof of `certificate` signed by `hub_key`, its device signing `nonce`, `server_key`
/// and `address`.
fn proof_of(
    certificate: &Certificate,
    hub_key: &SigningKey,
    device: &SigningKey,
    nonce: &[u8; 32],
    server_key: &[u8; 32],
    address: &str,
) -> JoinProof {
    let signed = sign(certificate, hub_key);
    JoinProof {
        certificate: signed.bytes,
        certificate_signature: signed.signature.to_vec(),
        address: address.into(),
        signature: sign_join(device, nonce, server_key, address).to_vec(),
    }
}

fn accepted_name(client: &mut TestClient) -> String {
    client.wait_for("AuthRegisterResponse", |m| match m {
        ServerToClientMessage::AuthRegisterResponse(r) => Some(r.username.clone()),
        _ => None,
    })
}

#[test]
fn an_offline_server_challenges_without_a_hub_and_ignores_any_proof() {
    let hub = TestHub::new();
    let server = TestServer::start_dedicated(WORLD_NAME);
    let mut client = TestClient::connect(server.addr, PLAYER_ID);
    let (_, _, announced) = challenge(&mut client);
    assert_eq!(announced, None);
    client.send(request_with("steve", None));
    assert_eq!(accepted_name(&mut client), "steve");

    // a proof that proves nothing changes nothing either
    let mut bogus = TestClient::connect(server.addr, PLAYER_ID + 1);
    challenge(&mut bogus);
    let proof = proof_of(
        &hub.certificate,
        &random_key(),
        &hub.device,
        &[0; 32],
        &[0; 32],
        "x",
    );
    bogus.send(request_with("bob", Some(proof)));
    assert_eq!(accepted_name(&mut bogus), "bob");
    // an offline server has no key file
    assert!(!server
        .tmp
        .path()
        .join(server::join::SERVER_KEY_FILE)
        .exists());
}

#[test]
fn a_hub_server_takes_a_valid_proof_and_names_the_player_after_its_certificate() {
    let hub = TestHub::new();
    let server = TestServer::start_hub(WORLD_NAME, hub.trust.clone());
    let mut client = TestClient::connect(server.addr, hub.player_id());
    let (nonce, server_key, announced) = challenge(&mut client);
    assert_eq!(announced.as_deref(), Some(TEST_HUB));

    client.send(request_with(
        "impostor",
        Some(hub.proof(&nonce, &server_key)),
    ));
    let auth = client.wait_for("AuthRegisterResponse", |m| match m {
        ServerToClientMessage::AuthRegisterResponse(r) => Some(r.clone()),
        _ => None,
    });
    assert_eq!(auth.username, "Alex");
    assert_eq!(auth.session_token, hub.player_id());
    assert!(server
        .tmp
        .path()
        .join(server::join::SERVER_KEY_FILE)
        .is_file());
}

/// The reason a hub server gives a client of id `client_id` that answers its challenge with
/// what `answer` makes of the nonce and the key of the server.
fn hub_refusal(
    server: &TestServer,
    client_id: u64,
    answer: impl FnOnce(&[u8; 32], &[u8; 32]) -> Option<JoinProof>,
) -> String {
    let mut client = TestClient::connect(server.addr, client_id);
    let (nonce, server_key, _) = challenge(&mut client);
    client.send(request_with("Alex", answer(&nonce, &server_key)));
    let reason = dismissed(&mut client);
    assert!(
        !client
            .inbox
            .iter()
            .any(|m| matches!(m, ServerToClientMessage::AuthRegisterResponse(_))),
        "the player was let in"
    );
    reason
}

#[test]
fn a_hub_server_dismisses_each_bad_proof_with_its_own_reason() {
    let hub = TestHub::new();
    let server = TestServer::start_hub(WORLD_NAME, hub.trust.clone());
    let id = hub.player_id();
    let (cert, key, device) = (&hub.certificate, &hub.key, &hub.device);
    let proof = |cert: &Certificate, key: &SigningKey, nonce: &[u8; 32], server_key: &[u8; 32]| {
        proof_of(cert, key, device, nonce, server_key, PUBLIC_ADDRESS)
    };

    assert_eq!(
        hub_refusal(&server, id, |_, _| None),
        server::join::no_proof(TEST_HUB)
    );

    let mut expired = cert.clone();
    expired.issued_at -= 2 * CERTIFICATE_LIFETIME_SECS;
    expired.expires_at -= 2 * CERTIFICATE_LIFETIME_SECS;
    let reason = hub_refusal(&server, id, |nonce, server_key| {
        Some(proof(&expired, key, nonce, server_key))
    });
    assert_eq!(reason, server::join::EXPIRED);

    let other_hub = random_key();
    let reason = hub_refusal(&server, id, |nonce, server_key| {
        Some(proof(cert, &other_hub, nonce, server_key))
    });
    assert_eq!(reason, server::join::UNKNOWN_HUB);

    let reason = hub_refusal(&server, id, |_, server_key| {
        Some(proof(cert, key, &[7; 32], server_key))
    });
    assert_eq!(reason, server::join::WRONG_SIGNATURE);

    let reason = hub_refusal(&server, id, |nonce, _| {
        Some(proof(cert, key, nonce, &[7; 32]))
    });
    assert_eq!(reason, server::join::WRONG_SIGNATURE);

    // a client that announces another id than its account's
    let reason = hub_refusal(&server, id ^ 1, |nonce, server_key| {
        Some(proof(cert, key, nonce, server_key))
    });
    assert_eq!(reason, server::join::WRONG_ID);

    let mut unnamed = cert.clone();
    unnamed.name = " ".into();
    let reason = hub_refusal(&server, id, |nonce, server_key| {
        Some(proof(&unnamed, key, nonce, server_key))
    });
    assert_eq!(reason, server::join::BAD_NAME);

    hub.trust.revoked.write().unwrap().insert(cert.id);
    let reason = hub_refusal(&server, id, |nonce, server_key| {
        Some(proof(cert, key, nonce, server_key))
    });
    assert_eq!(reason, server::join::REVOKED);
}

/// A server that passes the challenge of this one to its own players, and their proofs back,
/// gets proofs made for its own address: they do not open this one.
#[test]
fn a_proof_relayed_from_another_address_is_refused() {
    let hub = TestHub::new();
    let server = TestServer::start_hub(WORLD_NAME, hub.trust.clone());
    let relayed = "relay.test:8000";
    let reason = hub_refusal(&server, hub.player_id(), |nonce, server_key| {
        Some(proof_of(
            &hub.certificate,
            &hub.key,
            &hub.device,
            nonce,
            server_key,
            relayed,
        ))
    });
    assert_eq!(reason, server::join::wrong_address(relayed));
}

#[test]
fn a_proof_of_one_connection_does_not_open_the_next() {
    let hub = TestHub::new();
    let server = TestServer::start_hub(WORLD_NAME, hub.trust.clone());
    let mut first = TestClient::connect(server.addr, hub.player_id());
    let (nonce, server_key, _) = challenge(&mut first);
    let proof = hub.proof(&nonce, &server_key);
    first.transport.disconnect();

    // the id is free once the server saw the first connection go
    let start = Instant::now();
    let reason = loop {
        let mut second = TestClient::connect(server.addr, hub.player_id());
        second.pump();
        let deadline = Instant::now() + Duration::from_secs(1);
        while !second.client.is_connected()
            && !second.client.is_disconnected()
            && Instant::now() < deadline
        {
            second.pump();
        }
        if second.client.is_connected() {
            challenge(&mut second);
            second.send(request_with("Alex", Some(proof.clone())));
            break dismissed(&mut second);
        }
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "the second connection was never accepted"
        );
    };
    assert_eq!(reason, server::join::WRONG_SIGNATURE);
}

#[test]
fn a_player_whose_certificate_is_revoked_is_dismissed() {
    let hub = TestHub::new();
    let server = TestServer::start_hub(WORLD_NAME, hub.trust.clone());
    let mut client = TestClient::connect(server.addr, hub.player_id());
    let (nonce, server_key, _) = challenge(&mut client);
    client.send(request_with("Alex", Some(hub.proof(&nonce, &server_key))));
    assert_eq!(accepted_name(&mut client), "Alex");

    // as the thread that reads the list of the hub does
    hub.trust
        .revoked
        .write()
        .unwrap()
        .insert(hub.certificate.id);
    assert_eq!(dismissed(&mut client), server::join::REVOKED);
}

/// The accounts the hub of the tests knows: Bob, whose account is `BOB`. Another name is not
/// one of the hub, but "Unreachable", which the hub fails to answer.
fn hub_profile(_hub: &str, name: &str) -> Result<Option<Profile>, String> {
    match name {
        "Bob" => Ok(Some(Profile {
            id: BOB,
            username: "Bob".into(),
        })),
        "Unreachable" => Err("down".into()),
        "Slow" => {
            // the first question is the slowest
            if SLOW_ASKED.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                thread::sleep(Duration::from_millis(400));
            }
            Ok(Some(Profile {
                id: account(0x510),
                username: "Slow".into(),
            }))
        }
        _ => Ok(None),
    }
}

static SLOW_ASKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

const BOB: Uuid = account(0xb0b);

/// The account number `n`: its first bytes, from which the id of its player comes, are not zero.
const fn account(n: u128) -> Uuid {
    Uuid::from_u128(n << 64 | n)
}

impl TestHub {
    /// The certificate of the account `account`, named `name`, for the device of this hub.
    fn certificate_of(&self, account: Uuid, name: &str) -> Certificate {
        Certificate {
            account,
            name: name.into(),
            id: Uuid::from_u128(rand::random()),
            ..self.certificate.clone()
        }
    }

    /// Joins `server` with `certificate`, and returns the client once it is in.
    fn join(&self, server: &TestServer, certificate: &Certificate) -> TestClient {
        let mut client = self.connect(server, certificate);
        accepted_name(&mut client);
        client
    }

    /// Asks to join `server` with `certificate`.
    fn connect(&self, server: &TestServer, certificate: &Certificate) -> TestClient {
        let mut client = TestClient::connect(server.addr, player_id(&certificate.account));
        let (nonce, server_key, _) = challenge(&mut client);
        let proof = proof_of(
            certificate,
            &self.key,
            &self.device,
            &nonce,
            &server_key,
            PUBLIC_ADDRESS,
        );
        client.send(request_with(&certificate.name, Some(proof)));
        client
    }

    /// A server of this hub whose game folder holds the lists `files`.
    fn start_with_files(&self, files: &[(&str, String)]) -> TestServer {
        let tmp = tempfile::tempdir().unwrap();
        for (name, text) in files {
            std::fs::write(tmp.path().join(name), text).unwrap();
        }
        TestServer::start_hub_in(tmp, WORLD_NAME, self.trust.clone())
    }
}

const ALEX: Uuid = account(0xa1e);

fn account_entry(id: Uuid, name: &str) -> String {
    format!(r#"(id: "{id}", name: "{name}")"#)
}

/// Whether the list `text`, as the server writes it, has the entry of `id` named `name`.
fn has_entry(text: &str, id: Uuid, name: &str) -> bool {
    let squashed: String = text.split_whitespace().collect();
    squashed.contains(&format!(r#"(id:"{id}",name:"{name}",)"#))
}

/// Whether the operator `client` may still run `/give`.
fn may_give(client: &mut TestClient) -> bool {
    client.send(chat_message("/give dirt 1"));
    let answer = client.wait_for("the answer to /give", |m| match m {
        ServerToClientMessage::ChatMessage(c) if c.author == "Server" => Some(c.content.clone()),
        _ => None,
    });
    answer == "Gave 1 Dirt"
}

#[test]
fn an_operator_of_a_hub_is_its_account_and_stays_one_when_renamed() {
    let hub = TestHub::new();
    let ops = format!("[{}]", account_entry(ALEX, "Alex"));
    let server = hub.start_with_files(&[(server::OPS_FILE, ops)]);

    let mut renamed = hub.join(&server, &hub.certificate_of(ALEX, "Alexandra"));
    assert!(may_give(&mut renamed));
    // another account that has the name of the operator now is not one
    let mut other = hub.join(&server, &hub.certificate_of(account(2), "Alex"));
    assert!(!may_give(&mut other));
    // the entry has the new name, for whoever reads the file
    let ops = std::fs::read_to_string(server.tmp.path().join(server::OPS_FILE)).unwrap();
    assert!(
        ops.contains("Alexandra") && !ops.contains("\"Alex\""),
        "{ops}"
    );
}

#[test]
fn a_name_in_a_list_of_a_hub_is_rewritten_with_its_account_when_it_joins() {
    let hub = TestHub::new();
    let server = hub.start_with_files(&[
        (server::OPS_FILE, r#"["alex", "carol"]"#.into()),
        (
            server::WHITELIST_FILE,
            r#"(enabled: true, players: ["ALEX"])"#.into(),
        ),
    ]);
    let mut alex = hub.join(&server, &hub.certificate_of(ALEX, "Alex"));
    assert!(may_give(&mut alex));
    let read = |file| std::fs::read_to_string(server.tmp.path().join(file)).unwrap();
    let ops = read(server::OPS_FILE);
    assert!(has_entry(&ops, ALEX, "Alex"), "{ops}");
    // the name of a player that did not join yet stays a name
    assert!(ops.contains("\"carol\""), "{ops}");
    let whitelist = read(server::WHITELIST_FILE);
    assert!(has_entry(&whitelist, ALEX, "Alex"), "{whitelist}");
}

#[test]
fn a_banned_account_is_refused_whatever_its_name() {
    let hub = TestHub::new();
    let banned =
        format!(r#"[(id: "{ALEX}", name: "Alex", reason: Some("griefing")), (name: "Eve")]"#);
    let server = hub.start_with_files(&[(server::BANNED_FILE, banned)]);
    let mut client = hub.connect(&server, &hub.certificate_of(ALEX, "Somebody else"));
    assert_eq!(
        dismissed(&mut client),
        "You are banned from this server: griefing"
    );
    // a name only is banned by its name
    let mut eve = hub.connect(&server, &hub.certificate_of(account(5), "eve"));
    assert_eq!(dismissed(&mut eve), "You are banned from this server.");
    hub.join(&server, &hub.certificate_of(account(6), "Alex"));
}

#[test]
fn the_commands_of_a_hub_find_the_account_of_a_name_online_or_on_the_hub() {
    let hub = TestHub::new();
    let ops = format!("[{}]", account_entry(ALEX, "Alex"));
    let server = hub.start_with_files(&[(server::OPS_FILE, ops)]);
    let mut alex = hub.join(&server, &hub.certificate_of(ALEX, "Alex"));
    let carol = account(0xca401);
    let mut carol_client = hub.join(&server, &hub.certificate_of(carol, "Carol"));

    // Carol is online: the hub, which does not know her, is not asked
    alex.send(chat_message("/op Carol"));
    command_answer(&mut alex, "Made Carol an operator");
    assert!(may_give(&mut carol_client));

    alex.send(chat_message("/op Nobody"));
    command_answer(&mut alex, "The hub does not know a player named Nobody");
    alex.send(chat_message("/ban Unreachable"));
    command_answer(&mut alex, "Could not ask the hub for Unreachable: down");

    // Bob is not online: the hub tells who he is, and the game goes on meanwhile
    alex.send(chat_message("/op Bob"));
    command_answer(&mut alex, "Made Bob an operator");
    let ops = std::fs::read_to_string(server.tmp.path().join(server::OPS_FILE)).unwrap();
    assert!(has_entry(&ops, BOB, "Bob"), "{ops}");
    let mut bob = hub.join(&server, &hub.certificate_of(BOB, "Robert"));
    assert!(may_give(&mut bob));

    // banned by the account the hub gave, whatever he calls himself, and pardoned by it
    alex.send(chat_message("/ban Robert"));
    command_answer(&mut alex, "Banned Robert");
    assert_eq!(dismissed(&mut bob), "You are banned from this server.");
    let mut again = hub.connect(&server, &hub.certificate_of(BOB, "Bobby"));
    assert_eq!(dismissed(&mut again), "You are banned from this server.");
    alex.send(chat_message("/pardon Bob"));
    command_answer(&mut alex, "Pardoned Bob");
    hub.join(&server, &hub.certificate_of(BOB, "Bobby"));

    alex.send(chat_message("/whitelist add Bob"));
    command_answer(&mut alex, "Added Bob to the whitelist");
    let whitelist =
        std::fs::read_to_string(server.tmp.path().join(server::WHITELIST_FILE)).unwrap();
    assert!(has_entry(&whitelist, BOB, "Bob"), "{whitelist}");
}

#[test]
fn a_player_of_a_hub_is_saved_under_its_account_and_finds_its_old_file() {
    let hub = TestHub::new();
    let certificate = hub.certificate_of(ALEX, "Alex");
    let id = player_id(&ALEX);
    let tmp = tempfile::tempdir().unwrap();
    let players_dir = tmp.path().join("saves").join(WORLD_NAME).join("players");
    std::fs::create_dir_all(&players_dir).unwrap();
    // the file that a server of before named after the id of the player
    let old = Player::new(
        id,
        "Alex".into(),
        Vec3::new(0., 80., 0.),
        Transform::default(),
    );
    let old_file = players_dir.join(format!("{id}.ron"));
    std::fs::write(&old_file, ron::ser::to_string(&old).unwrap()).unwrap();
    let server = TestServer::start_hub_in(tmp, WORLD_NAME, hub.trust.clone());

    let mut client = hub.connect(&server, &certificate);
    let spawn = client.wait_for("AuthRegisterResponse", |m| match m {
        ServerToClientMessage::AuthRegisterResponse(r) => r
            .players
            .iter()
            .find(|player| player.id == id)
            .map(|player| player.data.position),
        _ => None,
    });
    assert_eq!(spawn, Vec3::new(0., 80., 0.));
    let new_file = players_dir.join(format!("{ALEX}.ron"));
    assert!(new_file.is_file() && !old_file.exists());

    // leaving saves it under its account only
    std::fs::remove_file(&new_file).unwrap();
    client.transport.disconnect();
    let start = Instant::now();
    while !new_file.is_file() {
        assert!(start.elapsed() < WAIT_TIMEOUT, "the player was not saved");
        thread::sleep(PUMP_INTERVAL);
    }
    assert!(!old_file.exists());
}

#[test]
fn a_player_banned_through_the_hub_is_dismissed_whatever_its_name_online() {
    let hub = TestHub::new();
    let ops = format!("[{}]", account_entry(ALEX, "Alex"));
    let server = hub.start_with_files(&[(server::OPS_FILE, ops)]);
    let mut alex = hub.join(&server, &hub.certificate_of(ALEX, "Alex"));
    // the name of its certificate is not the one the hub gives it now
    let mut bob = hub.join(&server, &hub.certificate_of(BOB, "Robert"));
    alex.send(chat_message("/ban Bob"));
    command_answer(&mut alex, "Looking up Bob...");
    command_answer(&mut alex, "Banned Bob");
    assert_eq!(dismissed(&mut bob), "You are banned from this server.");
}

#[test]
fn the_commands_of_a_player_run_in_the_order_it_typed_them_whatever_the_hub_speed() {
    let hub = TestHub::new();
    let ops = format!("[{}]", account_entry(ALEX, "Alex"));
    let server = hub.start_with_files(&[(server::OPS_FILE, ops)]);
    let mut alex = hub.join(&server, &hub.certificate_of(ALEX, "Alex"));
    alex.send(chat_message("/ban Slow"));
    alex.send(chat_message("/pardon Slow"));
    command_answer(&mut alex, "Banned Slow");
    command_answer(&mut alex, "Pardoned Slow");
    let banned = std::fs::read_to_string(server.tmp.path().join(server::BANNED_FILE)).unwrap();
    assert!(!banned.contains("Slow"), "{banned}");
}

const OWNER: Uuid = account(0x0123);

/// A hosted world whose members are Alex (a member) and Bob (an operator), owned by `OWNER`.
fn realm_config(members: &[(Uuid, &str, MemberRole)]) -> RealmConfig {
    RealmConfig {
        members: members
            .iter()
            .map(|&(id, username, role)| RealmMember {
                id,
                username: username.into(),
                role,
            })
            .collect(),
        owner: Some(AccountSummary {
            id: OWNER,
            username: "Olivia".into(),
        }),
        ..Default::default()
    }
}

fn alex_and_bob() -> RealmConfig {
    realm_config(&[
        (ALEX, "Alex", MemberRole::Member),
        (BOB, "Bob", MemberRole::Operator),
    ])
}

#[test]
fn a_hosted_world_lets_in_its_members_and_its_owner_and_its_operators_are_the_hubs() {
    let hub = TestHub::new();
    let (server, _hub_events) = TestServer::start_hosted(hub.trust.clone(), alex_and_bob());

    let mut alex = hub.join(&server, &hub.certificate_of(ALEX, "Alex"));
    assert!(!may_give(&mut alex));
    let mut bob = hub.join(&server, &hub.certificate_of(BOB, "Bob"));
    assert!(may_give(&mut bob));
    // the owner need not be a member
    let mut owner = hub.join(&server, &hub.certificate_of(OWNER, "Olivia"));
    assert!(may_give(&mut owner));

    let mut stranger = hub.connect(&server, &hub.certificate_of(account(7), "Eve"));
    assert_eq!(
        dismissed(&mut stranger),
        "You are not on the whitelist of this server."
    );
}

#[test]
fn a_hosted_world_leaves_its_members_to_the_hub() {
    let hub = TestHub::new();
    let (server, _hub_events) = TestServer::start_hosted(hub.trust.clone(), alex_and_bob());
    let mut bob = hub.join(&server, &hub.certificate_of(BOB, "Bob"));
    for command in [
        "/op Alex",
        "/deop Bob",
        "/ban Alex",
        "/pardon Alex",
        "/whitelist add Eve",
        "/whitelist list",
    ] {
        bob.send(chat_message(command));
        command_answer(
            &mut bob,
            "Manage the members of a realm from the game's Realms tab.",
        );
    }
    // it is still the hub's list, and nothing is written
    assert!(may_give(&mut bob));
    for file in [
        server::OPS_FILE,
        server::BANNED_FILE,
        server::WHITELIST_FILE,
    ] {
        assert!(!server.tmp.path().join(file).exists(), "{file} was written");
    }
}

#[test]
fn a_member_removed_from_a_hosted_world_is_dismissed_and_a_demoted_one_is_not_an_operator() {
    let hub = TestHub::new();
    let (server, hub_events) = TestServer::start_hosted(hub.trust.clone(), alex_and_bob());
    let mut alex = hub.join(&server, &hub.certificate_of(ALEX, "Alex"));
    let mut bob = hub.join(&server, &hub.certificate_of(BOB, "Bob"));
    assert!(may_give(&mut bob));

    hub_events
        .send(RealmEvent::Config(realm_config(&[
            (ALEX, "Alex", MemberRole::Operator),
            (BOB, "Bob", MemberRole::Member),
        ])))
        .unwrap();
    // the hub promoted Alex and demoted Bob, who is still a member
    let start = Instant::now();
    while !may_give(&mut alex) {
        assert!(start.elapsed() < WAIT_TIMEOUT, "Alex was not promoted");
    }
    assert!(!may_give(&mut bob));

    hub_events
        .send(RealmEvent::Config(realm_config(&[(
            ALEX,
            "Alex",
            MemberRole::Operator,
        )])))
        .unwrap();
    assert_eq!(dismissed(&mut bob), "You were removed from this world.");
    // and cannot come back
    let mut again = hub.connect(&server, &hub.certificate_of(BOB, "Bob"));
    assert_eq!(
        dismissed(&mut again),
        "You are not on the whitelist of this server."
    );
    assert!(may_give(&mut alex));
}

/// A lobby of the official network, with Alex muted when `alex_muted`.
fn lobby_config(alex_muted: bool) -> RealmConfig {
    RealmConfig {
        public: true,
        kind: rustcraft_protocol::api::RealmKind::Lobby,
        muted: if alex_muted { vec![ALEX] } else { Vec::new() },
        ..Default::default()
    }
}

#[test]
fn a_muted_player_cannot_chat_on_the_network_and_nobody_chats_too_fast() {
    let hub = TestHub::new();
    let (server, hub_events) = TestServer::start_hosted(hub.trust.clone(), lobby_config(true));
    let mut alex = hub.join(&server, &hub.certificate_of(ALEX, "Alex"));
    let mut bob = hub.join(&server, &hub.certificate_of(BOB, "Bob"));

    alex.send(chat_message("hello"));
    command_answer(&mut alex, "You are muted on the official server");
    // commands are not chat: a muted player still reports
    alex.send(chat_message("/report Bob spams"));
    command_answer(&mut alex, "Your report could not be sent: try again later");
    alex.send(chat_message("/report Alex me"));
    command_answer(&mut alex, "You cannot report yourself");
    alex.send(chat_message("/report Nobody why"));
    command_answer(&mut alex, "No player named Nobody is online");

    // five messages in ten seconds, then the server refuses
    for n in 0..5 {
        bob.send(chat_message(&format!("message {n}")));
        received_chat(&mut bob, &format!("message {n}"));
    }
    bob.send(chat_message("one too many"));
    command_answer(
        &mut bob,
        "You are sending messages too fast: wait a few seconds",
    );
    assert!(
        !alex.inbox.iter().any(
            |m| matches!(m, ServerToClientMessage::ChatMessage(c) if c.content == "one too many")
        ),
        "a message over the limit was relayed"
    );

    // unmuted by the hub, Alex chats again
    hub_events
        .send(RealmEvent::Config(lobby_config(false)))
        .unwrap();
    let start = Instant::now();
    loop {
        alex.send(chat_message("back"));
        let answer = alex.wait_for("ChatMessage", |m| match m {
            ServerToClientMessage::ChatMessage(c)
                if c.content == "back" || c.content.contains("muted") =>
            {
                Some(c.clone())
            }
            _ => None,
        });
        if answer.content == "back" && answer.author == "Alex" {
            break;
        }
        assert_eq!(answer.content, "You are muted on the official server");
        assert!(start.elapsed() < WAIT_TIMEOUT, "Alex was not unmuted");
    }
}

#[test]
fn report_is_only_available_on_the_official_server() {
    let hub = TestHub::new();
    let (server, _hub_events) = TestServer::start_hosted(hub.trust.clone(), alex_and_bob());
    let mut alex = hub.join(&server, &hub.certificate_of(ALEX, "Alex"));
    let _bob = hub.join(&server, &hub.certificate_of(BOB, "Bob"));
    alex.send(chat_message("/report Bob spams"));
    command_answer(
        &mut alex,
        "/report is only available on the official server",
    );
}

#[test]
fn a_hosted_world_stops_when_its_hub_no_longer_knows_it() {
    let hub = TestHub::new();
    let (mut server, hub_events) = TestServer::start_hosted(hub.trust.clone(), alex_and_bob());
    let _bob = hub.join(&server, &hub.certificate_of(BOB, "Bob"));
    hub_events.send(RealmEvent::Gone).unwrap();
    server.join_after_exit();
    // saved on the way out
    assert!(server.world_dir().join("players").is_dir());
}

/// A lobby of the official network on the authenticated transport, whose private key is `key`:
/// the hub's tokens name `203.0.113.5:25000`, its public address, beside its socket's.
fn secure_lobby_config(key: &[u8; 32]) -> RealmConfig {
    RealmConfig {
        netcode: Some(rustcraft_protocol::api::NetcodeConfig {
            private_key: rustcraft_protocol::identity::key_to_hex(key),
            addresses: vec!["203.0.113.5:25000".into()],
        }),
        // Alex runs it
        members: vec![RealmMember {
            id: ALEX,
            username: "Alex".into(),
            role: MemberRole::Operator,
        }],
        ..lobby_config(false)
    }
}

/// A connect token of the hub for `account` to the server at `addr` whose key is `key`.
fn hub_token(key: &[u8; 32], account: Uuid, addr: std::net::SocketAddr) -> Vec<u8> {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap();
    rustcraft_protocol::netcode::connect_token(key, &account, vec![addr], now).unwrap()
}

/// Pumps `clients` together for a while: none must get in.
fn stay_out(clients: &mut [&mut TestClient]) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        for client in clients.iter_mut() {
            client.pump();
            assert!(!client.client.is_connected(), "the client got in");
        }
    }
}

#[test]
fn a_server_of_the_network_lets_in_only_a_client_with_a_token_of_its_own_account() {
    let hub = TestHub::new();
    let key = [0x5a; 32];
    let (server, _hub_events) =
        TestServer::start_hosted(hub.trust.clone(), secure_lobby_config(&key));
    let alex = hub.certificate_of(ALEX, "Alex");

    // Without a token, as every other server is joined, the handshake never ends, nor with a
    // token made with another key, of another start or another server
    let mut bare = TestClient::connect(server.addr, player_id(&ALEX));
    let mut forged = TestClient::connect_with_token(&hub_token(&[1; 32], ALEX, server.addr));
    stay_out(&mut [&mut bare, &mut forged]);

    // With the token of another account, the connection is that account's: Alex's proof is refused
    let mut borrowed = TestClient::connect_with_token(&hub_token(&key, BOB, server.addr));
    let (nonce, server_key, _) = challenge(&mut borrowed);
    borrowed.send(request_with(
        "Alex",
        Some(hub.proof_of(&alex, &nonce, &server_key)),
    ));
    assert!(dismissed(&mut borrowed).contains("does not match your account"));

    // With a token of its own account, Alex is in
    let mut client = TestClient::connect_with_token(&hub_token(&key, ALEX, server.addr));
    let (nonce, server_key, _) = challenge(&mut client);
    client.send(request_with(
        "Alex",
        Some(hub.proof_of(&alex, &nonce, &server_key)),
    ));
    assert_eq!(accepted_name(&mut client), "Alex");

    // and its operators cannot send anyone where the hub did not place them: without a token
    // of the hub, the server sent to would not let the player in
    client.send(chat_message("/transfer Alex 203.0.113.5:25002"));
    command_answer(
        &mut client,
        "Only the hub sends players to another server of the official network",
    );
    assert!(!client
        .inbox
        .iter()
        .any(|m| matches!(m, ServerToClientMessage::Transfer { .. })));
}

#[test]
fn a_mod_of_the_lobby_queues_a_player_whom_the_hub_places_and_the_server_sends() {
    let token = rustcraft_protocol::netcode::encode_token(&[7, 8, 9]);
    let hub_api = server::mods::testing::FakeHub::start(move |route| match route {
        "POST /v1/network/queue" => (
            200,
            format!(r#"{{"host":"203.0.113.5","port":25002,"connect_token":"{token}"}}"#),
        ),
        _ => (404, r#"{"error":"not_found","message":"No."}"#.into()),
    });
    let tmp = tempfile::tempdir().unwrap();
    with_probe(&tmp);
    let hub = TestHub::new();
    // Alex runs the lobby, and so the probe's commands
    let lobby = RealmConfig {
        members: vec![RealmMember {
            id: ALEX,
            username: "Alex".into(),
            role: MemberRole::Operator,
        }],
        ..lobby_config(false)
    };
    let (server, _hub_events) =
        TestServer::start_hosted_in(tmp, hub.trust.clone(), lobby, &hub_api.url);
    let mut alex = hub.join(&server, &hub.certificate_of(ALEX, "Alex"));

    alex.send(chat_message("/probe net"));
    command_answer(&mut alex, "lobby");
    alex.send(chat_message("/probe queue floor"));
    command_answer(&mut alex, "ok");
    let (address, connect_token) = alex.wait_for("Transfer", |m| match m {
        ServerToClientMessage::Transfer {
            address,
            connect_token,
        } => Some((address.clone(), connect_token.clone())),
        _ => None,
    });
    assert_eq!(address, "203.0.113.5:25002");
    assert_eq!(connect_token.as_deref(), Some(&[7u8, 8, 9][..]));
    let queued = hub_api.requests("POST /v1/network/queue");
    assert_eq!(queued.len(), 1, "{queued:?}");
    assert!(queued[0].contains(&ALEX.to_string()), "{}", queued[0]);

    // the mod is told, and a lobby has no results
    alex.send(chat_message("/probe events"));
    let events = alex.wait_for("the events", |m| match m {
        ServerToClientMessage::ChatMessage(c) if c.content.contains("joined") => {
            Some(c.content.clone())
        }
        _ => None,
    });
    assert!(events.contains("queue-result"), "{events}");
    alex.send(chat_message("/probe report"));
    command_answer(&mut alex, "only a game instance has results");
}

impl TestHub {
    /// The proof of `certificate` for this challenge, at `PUBLIC_ADDRESS`.
    fn proof_of(
        &self,
        certificate: &Certificate,
        nonce: &[u8; 32],
        server_key: &[u8; 32],
    ) -> JoinProof {
        proof_of(
            certificate,
            &self.key,
            &self.device,
            nonce,
            server_key,
            PUBLIC_ADDRESS,
        )
    }
}

impl TestServer {
    /// A lobby of the official network as the realm agent runs it (`--network-pack lobby
    /// --ephemeral --world-type void`), with the members of `initial`, whose realm calls the hub
    /// at `url`. Its pack must be built (`just build-mods lobby`).
    fn start_network_lobby(
        trust: HubTrust,
        initial: RealmConfig,
        url: &str,
    ) -> (Self, std::sync::mpsc::Sender<RealmEvent>) {
        Self::start_network_pack("lobby", trust, initial, url)
    }

    /// A server of the official network running the network pack `pack` (the lobby, or a game
    /// whose `initial` realm names it).
    fn start_network_pack(
        pack: &str,
        trust: HubTrust,
        initial: RealmConfig,
        url: &str,
    ) -> (Self, std::sync::mpsc::Sender<RealmEvent>) {
        let folder = shared::paths::source_games().join(pack);
        server::mods::testing::assert_built(&folder);
        server::set_profile_lookup(hub_profile);
        let tmp = tempfile::tempdir().unwrap();
        let socket =
            server::acquire_local_ephemeral_udp_socket(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
        let addr = socket.local_addr().unwrap();
        let paths = GameFolderPaths {
            game_folder_path: tmp.path().to_path_buf(),
            assets_folder_path: tmp.path().join("assets"),
        };
        let config = GameServerConfig {
            world_name: pack.to_string(),
            is_solo: false,
            solo_host: None,
            saves: None,
            max_render_distance: shared::DEFAULT_MAX_RENDER_DISTANCE,
            max_players: shared::MAX_PLAYERS,
            new_world: shared::NewWorldSettings {
                seed: Some(1),
                generation: Some(shared::world::WorldGenSettings {
                    preset: shared::world::WorldPreset::Void,
                    villages: false,
                    dungeons: false,
                    ..Default::default()
                }),
                ..Default::default()
            },
            auth: ServerAuth::Hub(trust),
            content: Default::default(),
            mods: ModSource::Off,
        };
        let (sender, events) = std::sync::mpsc::channel();
        let realm = RealmWatch {
            initial,
            events,
            link: RealmLink::new(url, Uuid::nil(), "token".into()),
        };
        let options = server::ServerOptions {
            network_packs: vec![(pack.to_string(), folder)],
            ephemeral: true,
            telemetry: false,
            clock: Default::default(),
            bench: false,
            spawn_at_rim: None,
            park: None,
            habitants: false,
        };
        let handle = thread::spawn(move || {
            server::init_with_options(socket, None, config, paths, Some(realm), options).unwrap()
        });
        let server = Self {
            tmp,
            addr,
            status_addr: None,
            handle: Some(handle),
        };
        (server, sender)
    }
}

/// The feet of the players of the lobby pack's spawn (`common::SPAWN`), on the gold block south
/// of the crystal; those of a player in the zone of its portal to `floor`, in the opening of the
/// frame on the islet north-north-west of the Heart; on the jump pad of that islet back to the Heart;
/// and at the first ember of La Voie du Vertige (`common::embers`).
const LOBBY_SPAWN: Vec3 = Vec3::new(0.5, 65.0, 12.5);
const LOBBY_FLOOR_PORTAL: &str = "-51.5 74 -70.5";
const LOBBY_FLOOR_PAD: Vec3 = Vec3::new(-44.5, 74.0, -60.5);
/// The feet of a player on the landing of that pad's flight, on the Heart (`Pad::landing_feet`).
const LOBBY_FLOOR_PAD_LANDING: Vec3 = Vec3::new(-11.5, 65.0, -15.5);
const LOBBY_FIRST_EMBER: &str = "-11.5 61 -36.5";
/// The feet of a player in the zone of the portal of the Skyway's islet, south-east of the Heart; on
/// The Maze's islet (`common::ecole`): on its terrace before the École, at the École's stations
/// of the ice axes, the grapple and the wings, at the École's door, and under the École, fallen
/// into the clouds.
const LOBBY_SKYWAY_PORTAL: &str = "52.5 72 71.5";
const LOBBY_ECOLE_FRONT: Vec3 = Vec3::new(-81.5, 81.0, -47.5);
const LOBBY_ECOLE_AXES: Vec3 = Vec3::new(-94.5, 81.0, -57.5);
const LOBBY_ECOLE_GRAPPLE: Vec3 = Vec3::new(-79.5, 81.0, -61.5);
const LOBBY_ECOLE_WINGS: Vec3 = Vec3::new(-89.5, 87.0, -62.5);
const LOBBY_ECOLE_DOOR: Vec3 = Vec3::new(-89.5, 81.0, -40.5);
const LOBBY_ECOLE_UNDER: &str = "-89.5 30 -62.5";
/// The zipline of the École (`common::zipline_posts`): its top post, on a mast on the belvedere,
/// its bottom one, the feet of a player standing at the edge of the belvedere beside the top
/// post, and the station's gold block, under the end of the ride.
const LOBBY_ZIP_TOP: IVec3 = IVec3::new(-96, 88, -46);
const LOBBY_ZIP_BOTTOM: IVec3 = IVec3::new(-96, 84, -33);
const LOBBY_ZIP_BELVEDERE: Vec3 = Vec3::new(-94.5, 86.0, -45.5);
const LOBBY_ZIP_GOLD: IVec3 = IVec3::new(-96, 80, -34);

/// Waits until `client`'s own player is in adventure, standing where `feet` are.
fn in_adventure_at(client: &mut TestClient, feet: Vec3) {
    let id = client.id;
    let centre = feet + Vec3::Y * shared::players::PLAYER_HEIGHT / 2.0;
    client.wait_for_player("the player in adventure where it was put", |m| match m {
        u if u.id == id
            && u.game_mode == GameMode::Adventure
            && (u.movement.position - centre).length() < 0.3 =>
        {
            Some(())
        }
        _ => None,
    })
}

/// The next side panel `client` is shown whose lines hold `text`.
/// Waits for a line of the chat of the lang files, `key` with `args`.
fn received_lang_chat(client: &mut TestClient, key: &str, args: &[&str]) {
    let wanted = shared::messages::LangText {
        key: key.to_string(),
        args: args.iter().map(|arg| arg.to_string()).collect(),
    };
    client.wait_for(key, |m| match m {
        ServerToClientMessage::ModLangChat(text) if *text == wanted => Some(()),
        _ => None,
    });
}

fn sidebar_with(client: &mut TestClient, text: &str) -> Vec<String> {
    client.wait_for(text, |m| match m {
        ServerToClientMessage::ModSidebar { lines, .. }
            if lines.iter().any(|line| line.contains(text)) =>
        {
            Some(lines.clone())
        }
        _ => None,
    })
}

#[test]
fn the_lobby_pack_puts_arrivals_at_its_spawn_and_queues_whoever_enters_a_portal_or_plays() {
    let token = rustcraft_protocol::netcode::encode_token(&[4, 5, 6]);
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let hub_api = server::mods::testing::FakeHub::start(move |route| {
        if route == "POST /v1/network/queue" {
            // the first ask finds an instance starting, which the host asks again for
            if asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                return (202, r#"{"state":"starting"}"#.into());
            }
            return (
                200,
                format!(r#"{{"host":"203.0.113.5","port":25003,"connect_token":"{token}"}}"#),
            );
        }
        if route.starts_with("GET /v1/network/profiles/") {
            return (200, r#"{"coins":12,"played":5,"wins":3}"#.into());
        }
        if route == "GET /v1/network/games" {
            return (
                200,
                r#"[{"id":"floor","name":"Collapse","min_players":2,"max_players":12,"players":7,"instances":1}]"#
                    .into(),
            );
        }
        (404, r#"{"error":"not_found","message":"No."}"#.into())
    });
    let hub = TestHub::new();
    // the two may /tp, to walk into a portal at once
    let operator = |id, name: &str| RealmMember {
        id,
        username: name.into(),
        role: MemberRole::Operator,
    };
    let lobby = RealmConfig {
        members: vec![operator(ALEX, "Alex"), operator(BOB, "Bob")],
        ..lobby_config(false)
    };
    let (server, _hub_events) =
        TestServer::start_network_lobby(hub.trust.clone(), lobby, &hub_api.url);

    // Alex arrives in adventure at the spawn, its profile and the games in its side panel
    let mut alex = hub.connect(&server, &hub.certificate_of(ALEX, "Alex"));
    let commands = alex.wait_for("AuthRegisterResponse", |m| match m {
        ServerToClientMessage::AuthRegisterResponse(response) => Some(response.mod_names.clone()),
        _ => None,
    });
    in_adventure_at(&mut alex, LOBBY_SPAWN);
    // it stands on the island the worldgen laid over the void
    let idle: &[NetworkAction] = &[];
    let update = play(&mut alex, 1, &[idle; 10]);
    let centre = LOBBY_SPAWN + Vec3::Y * shared::players::PLAYER_HEIGHT / 2.0;
    assert!(
        (update.movement.position - centre).length() < 0.3,
        "{} instead of {centre}",
        update.movement.position
    );
    // the lines of the panel are keys of the lang files, which each client translates
    let line = shared::markup::lang_line;
    let lines = sidebar_with(&mut alex, &line("lobby.sidebar.shards", &["12"]));
    assert!(
        lines.contains(&line("lobby.sidebar.wins", &["3", "5"])),
        "{lines:?}"
    );
    let lines = sidebar_with(
        &mut alex,
        &line("lobby.sidebar.game", &["floor", "floor.name", "7"]),
    );
    // the chat suggests each game of the panel after /play
    let completion = shared::commands::complete("/play ", &commands).unwrap();
    let games = lines
        .iter()
        .filter_map(|line| shared::markup::parse_lang_line(line))
        .filter(|(key, _)| *key == "lobby.sidebar.game");
    for (_, args) in games {
        let suggested = completion.suggestions.iter().any(|s| s.text == args[0]);
        assert!(suggested, "{} is not suggested: {completion:?}", args[0]);
    }

    // /play: the instance starts, a second ask waits for the answer, then the hub places it
    alex.send(chat_message("/play"));
    command_answer(
        &mut alex,
        &line("minigame.command.usage", &["/play <game>"]),
    );
    alex.send(chat_message("/play course"));
    command_answer(&mut alex, &line("lobby.queue.course", &[]));
    received_lang_chat(&mut alex, "lobby.chat.starting", &["course.name"]);
    alex.send(chat_message("/play arena"));
    command_answer(&mut alex, &line("lobby.command.already_queued", &[]));
    let address = alex.wait_for("Transfer", |m| match m {
        ServerToClientMessage::Transfer { address, .. } => Some(address.clone()),
        _ => None,
    });
    assert_eq!(address, "203.0.113.5:25003");
    let queued = hub_api.requests("POST /v1/network/queue");
    assert_eq!(queued.len(), 2, "{queued:?}");
    assert!(
        queued.iter().all(|q| q.contains(r#""course""#)),
        "{queued:?}"
    );

    // Bob finds the first ember of La Voie du Vertige, steps on the jump pad of the islet of
    // Collapse, which throws him up towards the Heart, then walks into its portal: the lobby
    // asks the hub a place there
    let mut bob = hub.join(&server, &hub.certificate_of(BOB, "Bob"));
    in_adventure_at(&mut bob, LOBBY_SPAWN);
    bob.send(chat_message(&format!("/tp {LOBBY_FIRST_EMBER}")));
    let found = bob.wait_for("the first ember found", |m| match m {
        ServerToClientMessage::ModLangActionBar(text) if text.key == "lobby.ember.found" => {
            Some(text.args.clone())
        }
        _ => None,
    });
    assert_eq!(found, ["1", "12"]);
    sidebar_with(
        &mut bob,
        &shared::markup::lang_line("lobby.sidebar.embers", &["1", "12"]),
    );
    let pad = LOBBY_FLOOR_PAD;
    bob.send(chat_message(&format!("/tp {} {} {}", pad.x, pad.y, pad.z)));
    in_adventure_at(&mut bob, pad);
    let mut time_ms = 1;
    let risen = (0..20).any(|_| {
        let update = play(&mut bob, time_ms, &[idle; 2]);
        time_ms += 2;
        update.movement.position.y > pad.y + 4.0
    });
    assert!(risen, "Bob was not launched by the jump pad");
    // he holds a key across the flight, which pushes him off it: the lobby keeps him on it, to
    // its landing on the Heart
    let strafe: &[NetworkAction] = &[NetworkAction::MoveLeft];
    for _ in 0..40 {
        let update = play(&mut bob, time_ms, &[strafe; 2]);
        time_ms += 2;
        if update.movement.on_ground {
            break;
        }
    }
    let landed = play(&mut bob, time_ms, &[idle; 2]).movement.position;
    let landing = LOBBY_FLOOR_PAD_LANDING;
    assert!(
        (landed - landing).with_y(0.0).length() < 2.0 && (landed.y - 0.9 - landing.y).abs() < 0.5,
        "Bob came down at {landed}, not on the landing at {landing}"
    );
    bob.send(chat_message(&format!("/tp {LOBBY_FLOOR_PORTAL}")));
    let address = bob.wait_for("Transfer", |m| match m {
        ServerToClientMessage::Transfer { address, .. } => Some(address.clone()),
        _ => None,
    });
    assert_eq!(address, "203.0.113.5:25003");
    let queued = hub_api.requests("POST /v1/network/queue");
    assert_eq!(queued.len(), 3, "{queued:?}");
    assert!(queued[2].contains(r#""floor""#), "{}", queued[2]);
    assert!(queued[2].contains(&BOB.to_string()), "{}", queued[2]);
    received_lang_chat(&mut bob, "lobby.chat.sent", &["floor.name"]);
}

/// The items in the inventory of `client`'s own player, at its next update for which `pick`
/// holds.
fn items_when(
    client: &mut TestClient,
    what: &str,
    pick: impl Fn(&[ItemId]) -> bool,
) -> Vec<ItemId> {
    let id = client.id;
    client.wait_for_player(what, |m| match m {
        u if u.id == id => {
            let inventory = u.inventory.as_ref()?;
            let mut items: Vec<ItemId> = inventory.inner.values().map(|s| s.item_id).collect();
            items.sort_by_key(|item| format!("{item:?}"));
            pick(&items).then_some(items)
        }
        _ => None,
    })
}

/// Waits for the line `key` of the lobby over `client`'s hotbar.
fn action_bar(client: &mut TestClient, key: &str) {
    client.wait_for(key, |m| match m {
        ServerToClientMessage::ModActionBar { text } if text == key => Some(()),
        _ => None,
    })
}

#[test]
fn the_skyway_portal_queues_and_the_ecole_hands_its_gear_and_takes_it_back() {
    let token = rustcraft_protocol::netcode::encode_token(&[4, 5, 6]);
    let hub_api = server::mods::testing::FakeHub::start(move |route| {
        if route == "POST /v1/network/queue" {
            return (
                200,
                format!(r#"{{"host":"203.0.113.5","port":25004,"connect_token":"{token}"}}"#),
            );
        }
        (404, r#"{"error":"not_found","message":"No."}"#.into())
    });
    let hub = TestHub::new();
    let lobby = RealmConfig {
        members: vec![RealmMember {
            id: ALEX,
            username: "Alex".into(),
            role: MemberRole::Operator,
        }],
        ..lobby_config(false)
    };
    let (server, _hub_events) =
        TestServer::start_network_lobby(hub.trust.clone(), lobby, &hub_api.url);
    let mut alex = hub.join(&server, &hub.certificate_of(ALEX, "Alex"));
    in_adventure_at(&mut alex, LOBBY_SPAWN);

    // The film and the title of the Skyway's portal, and the signs of the École
    let mut wanted = vec![
        "portal.skyway",
        "title.skyway",
        "ecole",
        "ecole.slide",
        "ecole.mantle",
        "ecole.roll",
        "ecole.kick",
        "ecole.ice_wall",
        "ecole.grapple",
        "ecole.bounce",
        "ecole.zipline",
        "ecole.glide",
    ];
    let start = Instant::now();
    while !wanted.is_empty() {
        assert!(start.elapsed() < WAIT_TIMEOUT, "never set: {wanted:?}");
        let changes = alex.wait_for("the scenery of the lobby", |m| match m {
            ServerToClientMessage::Scenery(changes) => Some(changes.clone()),
            _ => None,
        });
        for change in changes {
            // the ids of a pack's scenery are under its name
            let id = match change {
                SceneryChange::Label {
                    id,
                    label: Some(label),
                } => {
                    if let Some(station) = id.strip_prefix("lobby/ecole.") {
                        assert_eq!(label.text.key, format!("lobby.ecole.{station}"));
                        let hint = label.subtitle.expect("a hint under the sign");
                        assert_eq!(hint.key, format!("lobby.ecole.{station}_hint"));
                    }
                    id
                }
                SceneryChange::Film { id, film: Some(_) } => id,
                _ => continue,
            };
            wanted.retain(|wanted| id.strip_prefix("lobby/") != Some(*wanted));
        }
    }

    // Walking into the École lends the accessories of the body, locked; the station of the ice
    // axes hands them, worn at the belt in place of the knee pads, the grapple's the grapple,
    // worn in the active slot, the tower the wings, each once
    let tp = |client: &mut TestClient, at: Vec3| {
        client.send(chat_message(&format!("/tp {} {} {}", at.x, at.y, at.z)));
        in_adventure_at(client, at);
    };
    tp(&mut alex, LOBBY_ECOLE_AXES);
    action_bar(&mut alex, "lobby.ecole.lent");
    action_bar(&mut alex, "lobby.ecole.given.ice_axes");
    let items = items_when(&mut alex, "the ice axes", |items| {
        items.contains(&ItemId::IceAxe)
    });
    assert_eq!(
        items,
        [
            ItemId::CramponSoles,
            ItemId::GripGloves,
            ItemId::IceAxe,
            ItemId::SlideGreaves
        ]
    );
    tp(&mut alex, LOBBY_ECOLE_GRAPPLE);
    action_bar(&mut alex, "lobby.ecole.given.grapple");
    items_when(&mut alex, "the grapple", |items| {
        items.contains(&ItemId::ChainGrapple) && items.contains(&ItemId::IceAxe)
    });
    tp(&mut alex, LOBBY_ECOLE_WINGS);
    action_bar(&mut alex, "lobby.ecole.given.wings");
    items_when(&mut alex, "the wings", |items| {
        items.contains(&ItemId::Elytra)
    });

    // A fall off the École puts back at its door, the gear kept
    alex.send(chat_message(&format!("/tp {LOBBY_ECOLE_UNDER}")));
    action_bar(&mut alex, "lobby.ecole.fell");
    in_adventure_at(&mut alex, LOBBY_ECOLE_DOOR);

    // Out of the École, on the terrace before it, the École takes its gear back, the slots
    // unlocked
    tp(&mut alex, LOBBY_ECOLE_FRONT);
    action_bar(&mut alex, "lobby.ecole.taken");
    alex.inbox.clear();
    items_when(&mut alex, "the gear taken back", <[ItemId]>::is_empty);
    let id = alex.id;
    alex.wait_for_player("the accessories unlocked", |m| match m {
        u if u.id == id => u
            .inventory
            .as_ref()
            .filter(|inventory| !inventory.accessories_locked())
            .map(|_| ()),
        _ => None,
    });

    // The portal of the Skyway's islet asks the hub a place in the Skyway
    alex.send(chat_message(&format!("/tp {LOBBY_SKYWAY_PORTAL}")));
    let address = alex.wait_for("Transfer", |m| match m {
        ServerToClientMessage::Transfer { address, .. } => Some(address.clone()),
        _ => None,
    });
    assert_eq!(address, "203.0.113.5:25004");
    let queued = hub_api.requests("POST /v1/network/queue");
    assert_eq!(queued.len(), 1, "{queued:?}");
    assert!(queued[0].contains(r#""skyway""#), "{}", queued[0]);
    received_lang_chat(&mut alex, "lobby.chat.sent", &["skyway.name"]);
}

/// What the hub of a lobby test answers about the habitants once the lobby reported its first:
/// that persona excluded (an account took its name), or the habitants turned off.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HabitantsTurn {
    Exclude,
    TurnOff,
}

/// A lobby whose hub allows the habitants until the lobby reports one, then answers as `turn`
/// says, and Alex in it: the reports the lobby made, in order, as they come.
fn lobby_with_habitants(
    turn: Option<HabitantsTurn>,
) -> (
    TestServer,
    TestClient,
    server::mods::testing::FakeHub,
    std::sync::Arc<std::sync::Mutex<Vec<Vec<u32>>>>,
) {
    let reports = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Vec<u32>>::new()));
    let kept = reports.clone();
    let first = std::sync::Mutex::new(None::<u32>);
    let hub_api = server::mods::testing::FakeHub::start_with_bodies(move |route, body| {
        if route != "PUT /v1/network/habitants" {
            return (404, r#"{"error":"not_found","message":"No."}"#.into());
        }
        let Some(turn) = turn else {
            // a hub that knows nothing of the habitants
            return (404, r#"{"error":"not_found","message":"No."}"#.into());
        };
        let report: serde_json::Value = serde_json::from_str(body).unwrap();
        let ids: Vec<u32> = report["habitants"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| id.as_u64().unwrap() as u32)
            .collect();
        let mut first = first.lock().unwrap();
        if first.is_none() {
            *first = ids.first().copied();
        }
        kept.lock().unwrap().push(ids);
        let policy = match (*first, turn) {
            (None, _) => serde_json::json!({"enabled": true, "population_factor": 1.0}),
            (Some(id), HabitantsTurn::Exclude) => {
                serde_json::json!({"enabled": true, "population_factor": 1.0, "excluded": [id]})
            }
            (Some(_), HabitantsTurn::TurnOff) => {
                serde_json::json!({"enabled": false, "population_factor": 1.0})
            }
        };
        (200, policy.to_string())
    });
    let hub = TestHub::new();
    let (server, _hub_events) =
        TestServer::start_network_lobby(hub.trust.clone(), lobby_config(false), &hub_api.url);
    let mut alex = hub.join(&server, &hub.certificate_of(ALEX, "Alex"));
    in_adventure_at(&mut alex, LOBBY_SPAWN);
    (server, alex, hub_api, reports)
}

/// Pumps `client` until `done` holds of the reports of the lobby, at most `most`.
fn until_reports(
    client: &mut TestClient,
    reports: &std::sync::Mutex<Vec<Vec<u32>>>,
    most: Duration,
    what: &str,
    done: impl Fn(&[Vec<u32>]) -> bool,
) {
    let start = Instant::now();
    loop {
        if done(&reports.lock().unwrap()) {
            return;
        }
        assert!(
            start.elapsed() < most,
            "timed out waiting for {what}: {:?}",
            reports.lock().unwrap()
        );
        client.pump();
    }
}

#[test]
fn a_lobby_whose_hub_has_not_allowed_habitants_runs_none_and_tells_it() {
    let (_server, mut alex, hub_api, _) = lobby_with_habitants(None);
    // the lobby tells the hub at once it runs none; past its first look at who comes (10 s),
    // still none, the tests' servers taking the habitants as off until the hub allows them
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(14) {
        alex.pump();
    }
    let told = hub_api.requests("PUT /v1/network/habitants");
    assert!(!told.is_empty());
    let none = |request: &String| {
        let (_, body) = request.split_once("\r\n\r\n").unwrap();
        serde_json::from_str::<serde_json::Value>(body).unwrap()
            == serde_json::json!({"habitants": []})
    };
    assert!(told.iter().all(none), "{told:?}");
    let joined = alex.inbox.iter().any(|m| {
        matches!(m, ServerToClientMessage::SystemChat(text)
            if text.key == "chat.system.joined" && text.args != ["Alex"])
    });
    assert!(!joined);
}

#[test]
fn the_lobby_sends_away_a_habitant_whose_persona_the_hub_excludes() {
    let (_server, mut alex, _hub_api, reports) = lobby_with_habitants(Some(HabitantsTurn::Exclude));
    // the hub allows them: one comes at the lobby's first look (10 s), and is told
    let most = Duration::from_secs(40);
    until_reports(&mut alex, &reports, most, "a habitant", |r| {
        r.iter().any(|ids| !ids.is_empty())
    });
    let first = reports
        .lock()
        .unwrap()
        .iter()
        .find(|ids| !ids.is_empty())
        .unwrap()[0];
    // the hub now excludes it: it leaves at the next look, and does not come back
    until_reports(&mut alex, &reports, most, "the habitant gone", |r| {
        r.last().is_some_and(|ids| !ids.contains(&first))
    });
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(12) {
        alex.pump();
    }
    let reports = reports.lock().unwrap();
    let since = reports
        .iter()
        .rposition(|ids| ids.contains(&first))
        .unwrap();
    assert!(
        reports[since + 1..].iter().all(|ids| !ids.contains(&first)),
        "{reports:?}"
    );
}

#[test]
fn the_lobby_sends_every_habitant_away_when_the_hub_turns_them_off() {
    let (_server, mut alex, _hub_api, reports) = lobby_with_habitants(Some(HabitantsTurn::TurnOff));
    let most = Duration::from_secs(40);
    until_reports(&mut alex, &reports, most, "a habitant", |r| {
        r.iter().any(|ids| !ids.is_empty())
    });
    // turned off: those there leave, and none comes
    until_reports(&mut alex, &reports, most, "the habitants gone", |r| {
        r.last().is_some_and(|ids| ids.is_empty())
    });
    let count = reports.lock().unwrap().len();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(12) {
        alex.pump();
    }
    let reports = reports.lock().unwrap();
    assert!(
        reports[count..].iter().all(|ids| ids.is_empty()),
        "{reports:?}"
    );
}

#[test]
fn the_ecole_zipline_is_caught_from_the_belvedere_and_ridden_down_to_its_gold() {
    let hub_api = server::mods::testing::FakeHub::start(|_| {
        (404, r#"{"error":"not_found","message":"No."}"#.into())
    });
    let hub = TestHub::new();
    let lobby = RealmConfig {
        members: vec![RealmMember {
            id: ALEX,
            username: "Alex".into(),
            role: MemberRole::Operator,
        }],
        ..lobby_config(false)
    };
    let (server, _hub_events) =
        TestServer::start_network_lobby(hub.trust.clone(), lobby, &hub_api.url);
    let mut alex = hub.join(&server, &hub.certificate_of(ALEX, "Alex"));
    in_adventure_at(&mut alex, LOBBY_SPAWN);

    // On the belvedere, at its edge beside the top post: the lobby strings the cable once the
    // chunks of both posts are loaded
    let feet = LOBBY_ZIP_BELVEDERE;
    alex.send(chat_message(&format!(
        "/tp {} {} {}",
        feet.x, feet.y, feet.z
    )));
    in_adventure_at(&mut alex, feet);
    let line = shared::world::Zipline::new(LOBBY_ZIP_TOP, LOBBY_ZIP_BOTTOM);
    alex.wait_for("the zipline of the École strung", |m| match m {
        ServerToClientMessage::Ziplines(lines) if lines.contains(&line) => Some(()),
        _ => None,
    });

    // Facing down the cable, its hand empty in adventure as the lobby leaves it, a press of use
    // hangs Alex from it
    let eye = feet + Vec3::Y * 1.62;
    let camera = Transform::from_translation(eye).looking_to(Vec3::new(0.0, -0.3, 1.0), Vec3::Y);
    let mut time_ms = 1;
    let mut ride = |client: &mut TestClient, actions: &[NetworkAction], frames: u64| {
        let inputs = (time_ms..time_ms + frames)
            .map(|time_ms| PlayerFrameInput {
                time_ms,
                delta_ms: 50,
                inputs: actions.iter().cloned().collect(),
                camera,
                ..Default::default()
            })
            .collect();
        time_ms += frames;
        client.send(ClientToServerMessage::PlayerInputs(inputs));
        let (id, last) = (client.id, time_ms - 1);
        client.wait_for_player("the inputs of the ride acknowledged", |m| match m {
            u if u.id == id && u.last_ack_time == last => Some(u.movement),
            _ => None,
        })
    };
    let caught = ride(&mut alex, &[NetworkAction::RightClick], 1);
    let zip = caught.footwork.zip.expect("hanging from the cable");
    assert_eq!(zip.line, line);

    // It slides down, the whole cable, and stops by the bottom post
    let mut fastest: f32 = 0.0;
    for _ in 0..16 {
        let state = ride(&mut alex, &[], 5);
        fastest = fastest.max(state.footwork.zip.expect("still hanging").speed.abs());
    }
    let end = ride(&mut alex, &[], 1);
    let zip = end.footwork.zip.expect("hanging at the end");
    assert_eq!(zip.speed, 0.0);
    let bottom = shared::world::zipline::tie_point(LOBBY_ZIP_BOTTOM);
    let from_bottom = line.point(zip.along).distance(bottom);
    let end_clear = shared::world::zipline::ZIPLINE_END_CLEAR;
    assert!((from_bottom - end_clear).abs() < 0.1, "{zip:?}");
    assert!(fastest > 8.0, "{fastest}");

    // Let go, it drops onto the gold block of the station
    let dropped = ride(&mut alex, &[NetworkAction::SneakOrFlyDown], 1);
    assert_eq!(dropped.footwork.zip, None);
    let landed = ride(&mut alex, &[], 20);
    assert!(landed.on_ground);
    let feet = landed.position - Vec3::Y * shared::players::PLAYER_HEIGHT / 2.0;
    let under = (feet - Vec3::Y * 0.5).floor().as_ivec3();
    assert_eq!(under, LOBBY_ZIP_GOLD, "{feet}");
}

#[test]
fn each_host_of_the_lobby_shows_the_card_of_its_own_islet() {
    let hub_api = server::mods::testing::FakeHub::start(|_| {
        (404, r#"{"error":"not_found","message":"No."}"#.into())
    });
    let hub = TestHub::new();
    let lobby = RealmConfig {
        members: vec![RealmMember {
            id: ALEX,
            username: "Alex".into(),
            role: MemberRole::Operator,
        }],
        ..lobby_config(false)
    };
    let (server, _hub_events) =
        TestServer::start_network_lobby(hub.trust.clone(), lobby, &hub_api.url);
    let mut alex = hub.join(&server, &hub.certificate_of(ALEX, "Alex"));
    in_adventure_at(&mut alex, LOBBY_SPAWN);

    // two islets share the mason, the cartographer and the farmer, the shepherd the Workshop's
    // Artisan, the librarian the hosts of Game Night and of the Hall: each shows its own mode,
    // with the rule of that mode first; Alex comes from the plaza before the frame, where the
    // host faces
    let mut time_ms = 1;
    for (game, kind, host, plaza, rule) in [
        (
            "replica",
            "mason",
            [8.5, 79.0, -79.5],
            [0.5, -84.5],
            "replica.intro.copy",
        ),
        (
            "pass",
            "mason",
            [-61.5, 71.0, 68.5],
            [-51.5, 68.5],
            "pass.intro.goal_hole",
        ),
        (
            "course",
            "cartographer",
            [-75.5, 81.0, -18.5],
            [-80.5, -26.5],
            "course.intro.checkpoints",
        ),
        (
            "descent",
            "cartographer",
            [76.5, 80.0, 19.5],
            [81.5, 27.5],
            "descent.intro.revive",
        ),
        (
            "wall",
            "shepherd",
            [-75.5, 76.0, 19.5],
            [-80.5, 27.5],
            "wall.intro.holes",
        ),
        (
            "skyway",
            "librarian",
            [42.5, 72.0, 68.5],
            [52.5, 68.5],
            "skyway.intro.kit",
        ),
        (
            "bedwars",
            "smith",
            [76.5, 76.0, -18.5],
            [81.5, -26.5],
            "bedwars.intro.bed",
        ),
        (
            "skyblock",
            "farmer",
            [62.5, 75.0, -67.5],
            [52.5, -67.5],
            "skyblock.intro.generator",
        ),
    ] {
        let kind = MobKind::named(kind).unwrap();
        let host = Vec3::from(host);
        let inward = (Vec3::new(plaza[0], host.y, plaza[1]) - host).normalize();
        let feet = host + inward * 2.0;
        alex.send(chat_message(&format!(
            "/tp {} {} {}",
            feet.x, feet.y, feet.z
        )));
        in_adventure_at(&mut alex, feet);
        let start = Instant::now();
        let card = loop {
            assert!(
                start.elapsed() < WAIT_TIMEOUT,
                "no card from the host of {game}"
            );
            alex.pump();
            // the host may have wandered a little: Alex stands 2 blocks from it, toward the
            // centre, and right-clicks it
            let Some(mob) = known_mobs(&alex)
                .into_values()
                .filter(|mob| mob.kind == kind && mob.position.distance(host) < 8.0)
                .min_by(|a, b| {
                    a.position
                        .distance(host)
                        .total_cmp(&b.position.distance(host))
                })
            else {
                continue;
            };
            let feet = Vec3::new(mob.position.x, host.y, mob.position.z) + inward * 2.0;
            alex.send(chat_message(&format!(
                "/tp {} {} {}",
                feet.x, feet.y, feet.z
            )));
            in_adventure_at(&mut alex, feet);
            let eye = feet + Vec3::Y * 1.62;
            let camera = Transform::from_translation(eye).looking_at(mob.position, Vec3::Y);
            let frame = |time_ms, pressed: bool| PlayerFrameInput {
                time_ms,
                delta_ms: 100,
                inputs: if pressed {
                    [NetworkAction::RightClick].into()
                } else {
                    Default::default()
                },
                camera,
                ..Default::default()
            };
            alex.send(ClientToServerMessage::PlayerInputs(vec![
                frame(time_ms, true),
                frame(time_ms + 1, false),
            ]));
            time_ms += 2;
            let waited = Instant::now();
            let card = loop {
                alex.pump();
                if let Some(index) = alex
                    .inbox
                    .iter()
                    .position(|m| matches!(m, ServerToClientMessage::RoundIntro(Some(_))))
                {
                    break Some(alex.inbox.remove(index));
                }
                if waited.elapsed() > Duration::from_secs(1) {
                    break None;
                }
            };
            if let Some(ServerToClientMessage::RoundIntro(Some(card))) = card {
                break card;
            }
        };
        assert_eq!(card.title, format!("{game}.name"));
        assert_eq!(card.goal, format!("{game}.intro.goal"));
        let rules: Vec<&str> = card.rules.iter().map(|rule| rule.text.as_str()).collect();
        assert_eq!(
            rules,
            [
                rule,
                &format!("lobby.card.{game}.two"),
                &format!("lobby.card.{game}.six")
            ]
        );
    }
}

#[test]
fn the_side_panel_of_the_maze_is_titled_with_a_key_its_players_read_in_their_language() {
    let hub_api = server::mods::testing::FakeHub::start(|_| {
        (404, r#"{"error":"not_found","message":"No."}"#.into())
    });
    let hub = TestHub::new();
    let course = RealmConfig {
        public: true,
        kind: rustcraft_protocol::api::RealmKind::Game,
        game: Some("course".into()),
        ..Default::default()
    };
    let (server, _hub_events) =
        TestServer::start_network_pack("course", hub.trust.clone(), course, &hub_api.url);
    let mut alex = hub.join(&server, &hub.certificate_of(ALEX, "Alex"));
    // the waiting room's panel, as every game's: the key of its name, never English text
    let title = alex.wait_for("the side panel", |m| match m {
        ServerToClientMessage::ModSidebar { title, lines } if !lines.is_empty() => {
            Some(title.clone())
        }
        _ => None,
    });
    assert_eq!(title, "course.name");
}

#[test]
fn the_lobby_shows_each_player_its_group_and_sends_a_member_after_its_leader() {
    let token = rustcraft_protocol::netcode::encode_token(&[7, 8, 9]);
    // what the hub says of the groups, which the test changes as the players act
    let groups = std::sync::Arc::new(std::sync::Mutex::new(r#"{"players":[]}"#.to_string()));
    let said = groups.clone();
    let hub_api = server::mods::testing::FakeHub::start(move |route| {
        match route {
        "PUT /v1/network/parties" => (200, said.lock().unwrap().clone()),
        "POST /v1/network/parties/command" => (
            200,
            r#"{"lines":[{"key":"party.invite.sent","args":["Bob"]}]}"#.into(),
        ),
        "POST /v1/network/queue" => (
            409,
            r#"{"error":"not_leader","message":"You are in Alex's group: only the leader takes the group into a game."}"#.into(),
        ),
        _ => (404, r#"{"error":"not_found","message":"No."}"#.into()),
    }
    });
    let hub = TestHub::new();
    let (server, _hub_events) =
        TestServer::start_network_lobby(hub.trust.clone(), lobby_config(false), &hub_api.url);
    let mut alex = hub.join(&server, &hub.certificate_of(ALEX, "Alex"));
    let mut bob = hub.join(&server, &hub.certificate_of(BOB, "Bob"));
    let lang = |message: &ServerToClientMessage| match message {
        ServerToClientMessage::ModLangChat(text) => Some(("chat", text.clone())),
        ServerToClientMessage::ModLangActionBar(text) => Some(("bar", text.clone())),
        _ => None,
    };
    let key_of = |client: &mut TestClient, kind: &'static str, key: &'static str| {
        client.wait_for(key, |message| {
            lang(message).filter(|(of, text)| *of == kind && text.key == key)
        })
    };

    // Alex invites Bob: the hub runs the command, and Alex is told its lines
    alex.send(chat_message("/party invite Bob"));
    let (_, sent) = key_of(&mut alex, "chat", "party.invite.sent");
    assert_eq!(sent.args, ["Bob"]);
    let asked = hub_api.requests("POST /v1/network/parties/command");
    assert!(asked[0].contains(r#""invite""#), "{}", asked[0]);
    assert!(asked[0].contains(&ALEX.to_string()), "{}", asked[0]);

    // The server tells the hub who is here; Bob learns of the invite in the chat, over the
    // hotbar, and in its panel
    *groups.lock().unwrap() = format!(
        r#"{{"players":[{{"account":"{BOB}","invited_by":["Alex"],"notices":[
            {{"chat":{{"key":"party.invite.received","args":["Alex"]}},
              "action_bar":{{"key":"party.invite.prompt","args":["Alex"]}}}}]}}]}}"#
    );
    key_of(&mut bob, "chat", "party.invite.received");
    let (_, prompt) = key_of(&mut bob, "bar", "party.invite.prompt");
    assert_eq!(prompt.args, ["Alex"]);
    let panel = bob.wait_for("Party", |message| match message {
        ServerToClientMessage::Party(Some(view)) => Some(view.clone()),
        _ => None,
    });
    assert_eq!(panel.invited_by, ["Alex"]);
    let told = hub_api.requests("PUT /v1/network/parties");
    let last = told.last().unwrap();
    assert!(
        last.contains(&ALEX.to_string()) && last.contains(&BOB.to_string()),
        "{last}"
    );

    // Bob, a member, walks to a game alone: the hub refuses, and Bob is told why in its
    // language
    bob.send(chat_message("/play course"));
    key_of(&mut bob, "bar", "party.queue.not_leader");

    // Both are in Alex's group, and Alex took it into an instance: Bob's server sends Bob there
    let members = format!(
        r#"{{"members":[{{"account":"{ALEX}","name":"Alex","leader":true,"place":"lobby"}},
                         {{"account":"{BOB}","name":"Bob","leader":false,"place":"lobby"}}]}}"#
    );
    *groups.lock().unwrap() = format!(
        r#"{{"players":[{{"account":"{ALEX}","party":{members}}},
            {{"account":"{BOB}","party":{members},
              "transfer":{{"host":"203.0.113.5","port":25004,"connect_token":"{token}"}}}}]}}"#
    );
    let panel = alex.wait_for("the group", |message| match message {
        ServerToClientMessage::Party(Some(view)) if !view.members.is_empty() => Some(view.clone()),
        _ => None,
    });
    assert_eq!(
        panel.members,
        [
            PartyPanelMember {
                name: "Alex".into(),
                leader: true,
                you: true,
                place: PartyPanelPlace::Lobby,
                crown: false,
                level: 1,
            },
            PartyPanelMember {
                name: "Bob".into(),
                leader: false,
                you: false,
                place: PartyPanelPlace::Lobby,
                crown: false,
                level: 1,
            },
        ]
    );
    let (address, connect_token) = bob.wait_for("Transfer", |message| match message {
        ServerToClientMessage::Transfer {
            address,
            connect_token,
        } => Some((address.clone(), connect_token.clone())),
        _ => None,
    });
    assert_eq!(address, "203.0.113.5:25004");
    assert_eq!(connect_token, Some(vec![7, 8, 9]));
}

#[test]
fn a_game_night_shows_its_standings_and_its_vote_and_the_crown_of_its_winner() {
    // the hub says the group of Alex and Bob votes for its third game, Alex crowned
    let members = format!(
        r#"{{"members":[{{"account":"{ALEX}","name":"Alex","leader":true,"place":"lobby","crown":true}},
                         {{"account":"{BOB}","name":"Bob","leader":false,"place":"lobby"}}]}}"#
    );
    let night = |vote: &str| {
        format!(
            r#"{{"stage":"vote","game":2,"multiplier":150,"players":2,"seconds":20,{vote}
                "standings":[{{"account":"{BOB}","name":"Bob","points":150,"gained":100,"color":6283775}},
                             {{"account":"{ALEX}","name":"Alex","points":150,"gained":50,"color":16738842}}],
                "options":[{{"game":"replica","votes":0}},{{"game":"wall","votes":1}},{{"game":"floor","votes":0}}]}}"#
        )
    };
    let answer = format!(
        r#"{{"players":[{{"account":"{ALEX}","party":{members},"night":{},"crown":true}},
                        {{"account":"{BOB}","party":{members},"night":{}}}]}}"#,
        night(""),
        night(r#""vote":2,"#)
    );
    let hub_api = server::mods::testing::FakeHub::start(move |route| match route {
        "PUT /v1/network/parties" => (200, answer.clone()),
        "POST /v1/network/parties/command" => (
            200,
            r#"{"lines":[{"key":"game_night.voted","args":["floor.name"]}]}"#.into(),
        ),
        _ => (404, r#"{"error":"not_found","message":"No."}"#.into()),
    });
    let hub = TestHub::new();
    let (server, _hub_events) =
        TestServer::start_network_lobby(hub.trust.clone(), lobby_config(false), &hub_api.url);
    let mut alex = hub.join(&server, &hub.certificate_of(ALEX, "Alex"));
    let mut bob = hub.join(&server, &hub.certificate_of(BOB, "Bob"));

    // each sees the standings, the options of the vote, its own vote and the countdown
    let standings = |client: &mut TestClient| {
        client.wait_for("GameNight", |message| match message {
            ServerToClientMessage::GameNight(Some(view)) => Some(view.clone()),
            _ => None,
        })
    };
    let seen = standings(&mut bob);
    assert_eq!(seen.stage, GameNightStage::Vote);
    assert_eq!((seen.game, seen.games, seen.multiplier), (2, 5, 150));
    assert_eq!(
        seen.rows
            .iter()
            .map(|row| (row.name.as_str(), row.points, row.color, row.you))
            .collect::<Vec<_>>(),
        [("Bob", 150, 0x5FE1FF, true), ("Alex", 150, 0xFF6A1A, false)]
    );
    assert_eq!(
        seen.options
            .iter()
            .map(|option| (option.game.as_str(), option.votes))
            .collect::<Vec<_>>(),
        [("replica.name", 0), ("wall.name", 1), ("floor.name", 0)]
    );
    assert_eq!(seen.vote, Some(2));
    assert!((18..=20).contains(&seen.seconds), "{}", seen.seconds);
    let first = standings(&mut alex);
    assert_eq!(first.vote, None);
    // the countdown is sent again as it runs
    let later = alex.wait_for("a second later", |message| match message {
        ServerToClientMessage::GameNight(Some(view)) if view.seconds < first.seconds => {
            Some(view.clone())
        }
        _ => None,
    });
    assert_eq!(later.rows, first.rows);
    // the crown of a night's winner shows in the group's panel
    let panel = alex.wait_for("Party", |message| match message {
        ServerToClientMessage::Party(Some(view)) => Some(view.clone()),
        _ => None,
    });
    assert!(panel.members[0].crown && !panel.members[1].crown);

    // a vote, and /start in the standings, go to the hub
    alex.send(chat_message("/night vote 3"));
    alex.wait_for("the answer", |message| match message {
        ServerToClientMessage::ModLangChat(text) if text.key == "game_night.voted" => Some(()),
        _ => None,
    });
    alex.send(chat_message("/start"));
    // each from a thread of its own, in any order
    let asked = || {
        let requests = hub_api.requests("POST /v1/network/parties/command");
        requests
            .iter()
            .map(|request| request.split_whitespace().collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    };
    // the fake hub answers every command alike
    alex.wait_for("the answer to /start", |message| match message {
        ServerToClientMessage::ModLangChat(text) if text.key == "game_night.voted" => Some(()),
        _ => None,
    });
    let asked = asked();
    assert!(
        asked.contains(r#""command":{"action":"night_vote","choice":3}"#),
        "{asked}"
    );
    assert!(
        asked.contains(r#""command":{"action":"night_ready"}"#),
        "{asked}"
    );
    // Play again is not a night's
    bob.send(chat_message("/again"));
    bob.wait_for("the refusal", |message| match message {
        ServerToClientMessage::ModLangChat(text) if text.key == "game_night.no_again" => Some(()),
        _ => None,
    });
    // the crowned winner talks with its crown
    alex.send(chat_message("good game"));
    received_chat(&mut alex, "good game");
    let said = received_chat(&mut bob, "good game");
    assert_eq!(said.author, "\u{265B} Alex");
}

#[test]
fn the_progress_the_hub_counted_shows_on_the_results_the_names_and_the_profile() {
    let credited = format!(
        r#"{{"credited":[{{"account":"{ALEX}","coins":12,"progress":{{"xp_before":80,"xp_after":130,
            "xp_lines":[{{"reason":"progress.xp.participation","xp":20}},{{"reason":"progress.xp.win","xp":30}}],
            "trophies":[{{"id":"first_round","game":"network","tier":"bronze","unlocked":true}}]}}}}]}}"#
    );
    let presence = format!(r#"{{"players":[],"levels":[{{"account":"{ALEX}","level":2}}]}}"#);
    let hub_api = server::mods::testing::FakeHub::start(move |route| {
        match route {
        "POST /v1/network/results" => (200, credited.clone()),
        "PUT /v1/network/parties" => (200, presence.clone()),
        "PUT /v1/network/phase" => (204, String::new()),
        route if route.starts_with("GET /v1/network/profiles/") => (
            200,
            r#"{"coins":42,"played":3,"wins":1,"games":[],"xp":130,"crown":true,
                "trophies":[{"id":"first_round","game":"network","tier":"bronze","unlocked":true}]}"#
                .into(),
        ),
        _ => (404, r#"{"error":"not_found","message":"No."}"#.into()),
    }
    });
    let tmp = tempfile::tempdir().unwrap();
    with_probe(&tmp);
    let hub = TestHub::new();
    // a game instance of the network, whose rounds the probe reports; Alex runs its commands
    let game = RealmConfig {
        members: vec![RealmMember {
            id: ALEX,
            username: "Alex".into(),
            role: MemberRole::Operator,
        }],
        public: true,
        kind: rustcraft_protocol::api::RealmKind::Game,
        game: Some("floor".into()),
        ..Default::default()
    };
    let (server, _hub_events) =
        TestServer::start_hosted_in(tmp, hub.trust.clone(), game, &hub_api.url);
    let mut alex = hub.join(&server, &hub.certificate_of(ALEX, "Alex"));

    // the level of Alex comes with the groups, for its name plate
    let id = alex.id;
    let levels = alex.wait_for("PlayerLevels", |m| match m {
        ServerToClientMessage::PlayerLevels(levels) if !levels.is_empty() => Some(levels.clone()),
        _ => None,
    });
    assert_eq!(levels, [(id, 2)]);

    // the round is reported; once the hub credited it, the results show how far Alex went
    alex.send(chat_message("/probe report"));
    command_answer(&mut alex, "ok");
    let start = Instant::now();
    loop {
        alex.send(chat_message("/probe events"));
        let heard = alex.wait_for("the events", |m| match m {
            ServerToClientMessage::ChatMessage(c) if c.content.contains("joined") => {
                Some(c.content.clone())
            }
            _ => None,
        });
        if heard.contains("report-result") {
            break;
        }
        assert!(start.elapsed() < WAIT_TIMEOUT, "never credited: {heard}");
        thread::sleep(Duration::from_millis(50));
    }
    alex.send(chat_message("/probe ceremony all"));
    let results = alex.wait_for("the results", |m| match m {
        ServerToClientMessage::RoundResults(Some(view)) => Some(view.clone()),
        _ => None,
    });
    let progress = results.progress.expect("the progress of the round");
    assert_eq!((progress.xp_before, progress.xp_after), (80, 130));
    assert_eq!(
        progress.lines,
        [
            ("progress.xp.participation".to_string(), 20),
            ("progress.xp.win".to_string(), 30)
        ]
    );
    // 130 XP: level 2, which the results roll up to
    assert_eq!(
        rustcraft_protocol::progression::level_of(progress.xp_after),
        2
    );
    assert_eq!(progress.trophies.len(), 1);
    assert_eq!(progress.trophies[0].id, "first_round");

    // /profile brings the profile the hub keeps, which opens its screen
    alex.send(chat_message("/profile"));
    let profile = alex.wait_for("the profile", |m| match m {
        ServerToClientMessage::Profile(view) => Some(view.clone()),
        _ => None,
    });
    assert_eq!(profile.name, "Alex");
    assert_eq!((profile.xp, profile.shards, profile.played), (130, 42, 3));
    assert!(profile.crown);
    assert_eq!(profile.trophies.len(), 1);
    assert!(profile.trophies[0].unlocked);
}

#[test]
fn the_workshop_opens_for_every_player_and_the_others_see_what_it_wears() {
    let worn = format!(r#"{{"account":"{ALEX}","looks":{{"trail":"trail_frost"}}}}"#);
    let presence = format!(r#"{{"players":[],"looks":[{worn}]}}"#);
    let hub_api = server::mods::testing::FakeHub::start(move |route| match route {
        "PUT /v1/network/parties" => (200, presence.clone()),
        "POST /v1/network/workshop" => (
            200,
            r#"{"coins":50,"owned":["trail_frost"],"looks":{"trail":"trail_frost"},
                "refused":"workshop.refused.owned"}"#
                .into(),
        ),
        route if route.starts_with("GET /v1/network/profiles/") => (
            200,
            r#"{"coins":50,"played":0,"wins":0,"cosmetics":["trail_frost"],
                "looks":{"trail":"trail_frost"}}"#
                .into(),
        ),
        _ => (404, r#"{"error":"not_found","message":"No."}"#.into()),
    });
    let tmp = tempfile::tempdir().unwrap();
    with_probe(&tmp);
    let hub = TestHub::new();
    let lobby = RealmConfig {
        public: true,
        kind: rustcraft_protocol::api::RealmKind::Lobby,
        ..alex_and_bob()
    };
    let (server, _hub_events) =
        TestServer::start_hosted_in(tmp, hub.trust.clone(), lobby, &hub_api.url);
    let mut alex = hub.join(&server, &hub.certificate_of(ALEX, "Alex"));
    let mut bob = hub.join(&server, &hub.certificate_of(BOB, "Bob"));

    // Alex, no operator, buys in the Workshop and opens its profile
    alex.send(chat_message("/workshop buy trail_frost"));
    let workshop = alex.wait_for("the Workshop", |m| match m {
        ServerToClientMessage::Workshop(view) => Some(view.clone()),
        _ => None,
    });
    assert_eq!(workshop.shards, 50);
    assert_eq!(workshop.owned, ["trail_frost"]);
    assert_eq!(workshop.looks.trail.as_deref(), Some("trail_frost"));
    assert_eq!(workshop.refused.as_deref(), Some("workshop.refused.owned"));
    alex.send(chat_message("/profile"));
    let profile = alex.wait_for("the profile", |m| match m {
        ServerToClientMessage::Profile(view) => Some(view.clone()),
        _ => None,
    });
    assert_eq!(profile.cosmetics, ["trail_frost"]);
    assert_eq!(profile.looks.trail.as_deref(), Some("trail_frost"));

    // Bob sees the trail of Alex
    let id = alex.id;
    let looks = bob.wait_for("PlayerLooks", |m| match m {
        ServerToClientMessage::PlayerLooks(looks) if !looks.is_empty() => Some(looks.clone()),
        _ => None,
    });
    assert_eq!(looks.len(), 1);
    assert_eq!(looks[0].0, id);
    assert_eq!(looks[0].1.trail.as_deref(), Some("trail_frost"));

    // a mod opens the Workshop for a player, as the Artisan of the lobby does
    bob.send(chat_message("/probe screen workshop"));
    command_answer(&mut bob, "ok");
    bob.wait_for("the Workshop", |m| match m {
        ServerToClientMessage::Workshop(_) => Some(()),
        _ => None,
    });
    bob.send(chat_message("/probe screen nowhere"));
    command_answer(&mut bob, "there is no screen nowhere");
}

#[test]
fn the_hall_of_records_stands_the_holders_for_everyone_and_opens_the_rivalries() {
    let hall = format!(
        r#"{{"records":[{{"game":"course","holder":{{"account":"{ALEX}","name":"Alex","skin":"Miner"}},
            "value":{{"kind":"time","value":61000}}}}],
            "crowns":[{{"account":"{BOB}","name":"Bob","skin":"Nobody"}}]}}"#
    );
    let rival = format!(
        r#"{{"account":"{BOB}","name":"Bob","rounds":3,"wins":1,"losses":2,"streak":-2,"nemesis":true,
            "bests":[{{"game":"course","mine":{{"kind":"time","value":61000}},
            "theirs":{{"kind":"time","value":65000}}}}]}}"#
    );
    let profile = format!(r#"{{"coins":0,"played":3,"wins":1,"rivals":[{rival}]}}"#);
    let hub_api = server::mods::testing::FakeHub::start(move |route| match route {
        "PUT /v1/network/parties" => (200, r#"{"players":[]}"#.into()),
        "GET /v1/network/hall" => (200, hall.clone()),
        route if route.starts_with("GET /v1/network/profiles/") => (200, profile.clone()),
        _ => (404, r#"{"error":"not_found","message":"No."}"#.into()),
    });
    let tmp = tempfile::tempdir().unwrap();
    with_probe(&tmp);
    let hub = TestHub::new();
    let lobby = RealmConfig {
        public: true,
        kind: rustcraft_protocol::api::RealmKind::Lobby,
        ..alex_and_bob()
    };
    let (server, _hub_events) =
        TestServer::start_hosted_in(tmp, hub.trust.clone(), lobby, &hub_api.url);
    let mut alex = hub.join(&server, &hub.certificate_of(ALEX, "Alex"));
    let mut bob = hub.join(&server, &hub.certificate_of(BOB, "Bob"));

    // the lobby sets its plinths: everyone sees the holders on them, a plinth with none bare
    bob.send(chat_message("/probe hall"));
    command_answer(&mut bob, "ok");
    let figures = alex.wait_for("the statues", |m| match m {
        ServerToClientMessage::Figures(figures) if !figures.is_empty() => Some(figures.clone()),
        _ => None,
    });
    assert_eq!(figures.len(), 2, "{figures:?}");
    let (record, crown) = (&figures[0], &figures[1]);
    assert_eq!(record.name, "Alex");
    assert_eq!(record.skin, PlayerSkin::BuiltIn("Miner".into()));
    assert_eq!(
        record.holds,
        FigureHolds::Record {
            game: "course".into(),
            record: RecordView::Time(61_000),
        }
    );
    assert_eq!(record.at, Vec3::new(0.5, 65.0, 0.5));
    assert!((record.yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
    // a skin the game does not ship is worn as the default
    assert_eq!(
        (crown.name.as_str(), &crown.skin, &crown.holds),
        ("Bob", &PlayerSkin::default(), &FigureHolds::Crown)
    );

    // the Archivist opens the profile on its Carnet des rivalités (the fake hub answers one
    // profile to every account)
    bob.send(chat_message("/probe screen rivals"));
    command_answer(&mut bob, "ok");
    let profile = bob.wait_for("the profile", |m| match m {
        ServerToClientMessage::Profile(view) => Some(view.clone()),
        _ => None,
    });
    assert!(profile.open_rivals);
    assert_eq!(
        profile.rivals,
        [RivalView {
            name: "Bob".into(),
            rounds: 3,
            wins: 1,
            losses: 2,
            streak: -2,
            nemesis: true,
            bests: vec![(
                "course".into(),
                RecordView::Time(61_000),
                RecordView::Time(65_000)
            )],
        }]
    );

    // the statues go with the plinths
    bob.send(chat_message("/probe hall none"));
    command_answer(&mut bob, "ok");
    alex.wait_for("no statue", |m| match m {
        ServerToClientMessage::Figures(figures) if figures.is_empty() => Some(()),
        _ => None,
    });
}

#[test]
fn an_arrival_at_the_lobby_is_not_hurt_in_the_crystal_at_the_origin() {
    let hub_api = server::mods::testing::FakeHub::start(|_| {
        (404, r#"{"error":"not_found","message":"No."}"#.into())
    });
    let hub = TestHub::new();
    let (server, _hub_events) =
        TestServer::start_network_lobby(hub.trust.clone(), lobby_config(false), &hub_api.url);

    // The server puts a newcomer of a void world over the origin, in the Heartcrystal, before
    // the lobby moves it to its spawn: it must not have burnt nor choked there
    let mut alex = hub.join(&server, &hub.certificate_of(ALEX, "Alex"));
    in_adventure_at(&mut alex, LOBBY_SPAWN);
    let idle: &[NetworkAction] = &[];
    let update = play(&mut alex, 1, &[idle; 20]);
    assert_eq!(update.burning_ticks, 0, "Alex burns at the spawn");
    assert_eq!(update.health, shared::players::game_mode::MAX_HEALTH);
    let burnt = alex
        .players
        .queued()
        .iter()
        .any(|u| u.id == alex.id && u.burning_ticks > 0);
    assert!(!burnt, "Alex burnt on its arrival");
}

/// The week of the season a mod reads (`network.season`), as the probe answers `/probe season`
/// of `client`.
fn season_read(client: &mut TestClient) -> String {
    client.send(chat_message("/probe season"));
    client.wait_for("the season", |m| match m {
        ServerToClientMessage::ChatMessage(c)
            if c.author == "Server"
                && (c.content == "no season" || c.content.starts_with("season ")) =>
        {
            Some(c.content.clone())
        }
        _ => None,
    })
}

#[test]
fn the_mods_of_the_network_read_the_week_of_the_season_of_the_last_config() {
    let week = |week: u32, featured: &str| rustcraft_protocol::api::SeasonWeek {
        number: 1,
        week,
        featured: featured.into(),
    };
    let tmp = tempfile::tempdir().unwrap();
    with_probe(&tmp);
    let hub = TestHub::new();
    let lobby = |season| RealmConfig {
        public: true,
        kind: rustcraft_protocol::api::RealmKind::Lobby,
        season,
        ..alex_and_bob()
    };
    let (server, hub_events) = TestServer::start_hosted_in(
        tmp,
        hub.trust.clone(),
        lobby(Some(week(1, "floor"))),
        "http://127.0.0.1:9",
    );
    let mut bob = hub.join(&server, &hub.certificate_of(BOB, "Bob"));
    assert_eq!(season_read(&mut bob), "season 1 week 1: floor");

    // a new week puts another mode on the poster, then the season is over
    for (next, read) in [
        (Some(week(2, "course")), "season 1 week 2: course"),
        (None, "no season"),
    ] {
        hub_events.send(RealmEvent::Config(lobby(next))).unwrap();
        let start = Instant::now();
        while season_read(&mut bob) != read {
            assert!(start.elapsed() < WAIT_TIMEOUT, "the season is not {read}");
        }
    }
}

#[test]
fn the_lobby_tells_the_featured_mode_of_the_season_to_every_arrival_and_by_its_board() {
    let hub_api = server::mods::testing::FakeHub::start(|route| match route {
        "PUT /v1/network/parties" => (200, r#"{"players":[]}"#.into()),
        _ => (404, r#"{"error":"not_found","message":"No."}"#.into()),
    });
    let hub = TestHub::new();
    let lobby = RealmConfig {
        members: vec![RealmMember {
            id: ALEX,
            username: "Alex".into(),
            role: MemberRole::Operator,
        }],
        season: Some(rustcraft_protocol::api::SeasonWeek {
            number: 1,
            week: 3,
            featured: "arena".into(),
        }),
        ..lobby_config(false)
    };
    let (server, _hub_events) =
        TestServer::start_network_lobby(hub.trust.clone(), lobby, &hub_api.url);
    let mut alex = hub.join(&server, &hub.certificate_of(ALEX, "Alex"));
    let told = alex.wait_for("the featured mode told", |m| match m {
        ServerToClientMessage::ModLangChat(text) if text.key == "lobby.featured" => {
            Some(text.args.clone())
        }
        _ => None,
    });
    assert_eq!(told, ["arena.name", "1", "3"]);
    // the board of the Heart says it
    in_adventure_at(&mut alex, LOBBY_SPAWN);
    alex.send(chat_message("/tp 15.5 65 15.5"));
    let board = alex.wait_for("the board's line", |m| match m {
        ServerToClientMessage::ModLangActionBar(text) if text.key == "lobby.place.board_season" => {
            Some(text.args.clone())
        }
        _ => None,
    });
    assert_eq!(board, ["arena.name"]);
}
