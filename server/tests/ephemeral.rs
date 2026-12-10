//! A server of the official network (`--ephemeral --world-type void`): it writes nothing, and a
//! player joins it with nothing, however often it comes back.

use bevy_renet::netcode::{ClientAuthentication, NetcodeClientTransport};
use bevy_renet::RenetClient;
use shared::messages::{
    AuthRegisterRequest, ChatMessageRequest, ClientToServerMessage, ServerToClientMessage,
};
use shared::players::Inventory;
use shared::world::{WorldGenSettings, WorldPreset};
use shared::{
    game_message_to_payload, get_shared_renet_config, payload_to_game_message,
    ChannelResolvableExt, GameFolderPaths, GameServerConfig, ModSource, NewWorldSettings,
    ServerAuth, PROTOCOL_HASH,
};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

/// What a wait gives up after: a hang, never a loaded machine, is that slow
/// (`docs/how-to/run-the-tests.md`, "A loaded machine").
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const PUMP_INTERVAL: Duration = Duration::from_millis(5);

/// Every file and folder under `dir`, sorted.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut left = vec![dir.to_path_buf()];
    while let Some(dir) = left.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                left.push(path.clone());
            }
            found.push(path);
        }
    }
    found.sort();
    found
}

/// Starts an ephemeral void server whose operators are `ops` in a game folder of its own, and
/// returns that folder and the address of the server. Nothing stops it: its thread lasts until
/// the test ends.
fn start_server(ops: &str) -> (tempfile::TempDir, SocketAddr) {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join(server::OPS_FILE), ops).unwrap();
    let paths = GameFolderPaths {
        game_folder_path: tmp.path().to_path_buf(),
        assets_folder_path: tmp.path().join("assets"),
    };
    let socket =
        server::acquire_local_ephemeral_udp_socket(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
    let addr = socket.local_addr().unwrap();
    let config = GameServerConfig {
        world_name: "lobby".to_string(),
        is_solo: false,
        solo_host: None,
        saves: None,
        max_render_distance: shared::DEFAULT_MAX_RENDER_DISTANCE,
        max_players: shared::MAX_PLAYERS,
        new_world: NewWorldSettings {
            seed: Some(1),
            generation: Some(WorldGenSettings {
                preset: WorldPreset::Void,
                villages: false,
                dungeons: false,
                ..Default::default()
            }),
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
    players: server::testing::PlayerViews,
    last_pump: Instant,
}

impl TestClient {
    fn connect(server_addr: SocketAddr, client_id: u64) -> Self {
        let authentication = ClientAuthentication::Unsecure {
            server_addr,
            client_id,
            user_data: None,
            protocol_id: PROTOCOL_HASH,
        };
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap();
        Self {
            client: RenetClient::new(get_shared_renet_config()),
            transport: NetcodeClientTransport::new(now, authentication, socket).unwrap(),
            inbox: Vec::new(),
            players: server::testing::PlayerViews::new(client_id),
            last_pump: Instant::now(),
        }
    }

    fn pump(&mut self) {
        let dt = self.last_pump.elapsed();
        self.last_pump = Instant::now();
        self.client.update(dt);
        if self.transport.update(dt, &mut self.client).is_ok() {
            for channel in server::testing::STC_READ_ORDER {
                while let Some(payload) = self.client.receive_message(channel) {
                    let message = payload_to_game_message(&payload).unwrap();
                    self.players.read(&message);
                    self.inbox.push(message);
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

    /// Connects and authenticates as `username`, and returns the inventory the server first
    /// tells it of.
    fn join(&mut self, username: &str) -> Inventory {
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
                chunk_cache: false,
            }
            .into(),
        );
        self.wait_for("AuthRegisterResponse", |m| match m {
            ServerToClientMessage::AuthRegisterResponse(r) => Some(r.username.clone()),
            _ => None,
        });
        self.next_inventory()
    }

    /// The next inventory of its player the server tells it of.
    fn next_inventory(&mut self) -> Inventory {
        self.wait_for_player("the inventory", |update| update.inventory.clone())
    }

    fn say(&mut self, content: &str) {
        self.send(ClientToServerMessage::ChatMessage(ChatMessageRequest {
            content: content.to_string(),
        }));
    }

    fn answer(&mut self, starting: &str) -> String {
        self.wait_for(starting, |m| match m {
            ServerToClientMessage::ChatMessage(chat) if chat.content.starts_with(starting) => {
                Some(chat.content.clone())
            }
            _ => None,
        })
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

#[test]
fn an_ephemeral_server_writes_nothing_and_a_player_comes_back_with_nothing() {
    let (game_folder, address) = start_server(r#"["Alice"]"#);
    let before = files_under(game_folder.path());
    assert_eq!(before, [game_folder.path().join(server::OPS_FILE)]);

    let mut alice = TestClient::connect(address, 1);
    assert!(alice.join("Alice").inner.is_empty());
    alice.say("/give dirt 5");
    alice.answer("Gave");
    let start = Instant::now();
    while alice.next_inventory().inner.is_empty() {
        assert!(start.elapsed() < WAIT_TIMEOUT, "the dirt never came");
    }
    // a whole world of rules for the network, and the mode of its maps
    alice.say("/gamerule hunger false");
    assert_eq!(alice.answer("hunger"), "hunger set to false");
    alice.say("/gamemode adventure");
    assert_eq!(alice.answer("Game mode"), "Game mode set to adventure");
    // leaving saves the world and the player, which an ephemeral server drops
    alice.leave();

    let mut alice = TestClient::connect(address, 1);
    let inventory = alice.join("Alice");
    assert!(
        inventory.inner.is_empty(),
        "the player came back with {:?}",
        inventory.inner
    );
    alice.leave();
    // the writer had the time to write, had it been one
    thread::sleep(Duration::from_millis(500));
    assert_eq!(files_under(game_folder.path()), before);
}
