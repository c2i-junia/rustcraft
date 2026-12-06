//! A player sent from one server to another (`ServerToClientMessage::Transfer`): two dedicated
//! servers, a client of the first one told by `/transfer` to go to the second one, which it
//! joins and plays on, as the game's client does in a session of the official network.

use bevy_renet::netcode::{ClientAuthentication, NetcodeClientTransport};
use bevy_renet::RenetClient;
use shared::messages::{
    AuthRegisterRequest, ChatMessageRequest, ClientToServerMessage, ServerToClientMessage,
};
use shared::{
    game_message_to_payload, get_shared_renet_config, payload_to_game_message,
    ChannelResolvableExt, GameFolderPaths, GameServerConfig, ModSource, ServerAuth, PROTOCOL_ID,
    STC_AUTH_CHANNEL, STC_CHUNK_DATA_CHANNEL, STC_MOB_MOTION_CHANNEL, STC_STANDARD_CHANNEL,
};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

/// What a wait gives up after: a hang, never a loaded machine, is that slow (`docs/TESTING.md`).
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const PUMP_INTERVAL: Duration = Duration::from_millis(5);
/// A seed whose terrain is bare and level around the spawn column.
const FLAT_SPAWN_SEED: u32 = 147;

/// Starts a dedicated server whose operators are `ops` (a RON list of names) on a loopback
/// port, and returns its address. Nothing stops it: its thread lasts until the test ends.
fn start_server(world_name: &str, ops: &str) -> (tempfile::TempDir, SocketAddr) {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join(server::OPS_FILE), ops).unwrap();
    let world_dir = tmp.path().join("saves").join(world_name);
    std::fs::create_dir_all(&world_dir).unwrap();
    std::fs::write(
        world_dir.join("world.ron"),
        format!(
            r#"(format_version: 2, name: "{world_name}", seed: ({FLAT_SPAWN_SEED}), time: 0, mobs: {{}})"#
        ),
    )
    .unwrap();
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
        new_world: Default::default(),
        auth: ServerAuth::Offline,
        content: Default::default(),
        mods: ModSource::Off,
    };
    thread::spawn(move || server::init(socket, config, paths).unwrap());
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

    /// Connects, authenticates as `username` and waits for the chunks: the player is in the
    /// game, as the game's client enters it once the chunks around the spawn are in.
    fn join(&mut self, username: &str) {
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
        self.wait_for("the chunks of the spawn", |m| match m {
            ServerToClientMessage::WorldUpdate(update) if !update.new_map.is_empty() => Some(()),
            _ => None,
        });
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

    /// Leaves the server as the game's client does when it follows a transfer.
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
fn a_player_transferred_by_an_operator_joins_the_other_server_and_plays_there() {
    let (_lobby_dir, lobby) = start_server("lobby", r#"["Alice"]"#);
    let (_game_dir, game) = start_server("game", "[]");

    let mut alice = TestClient::connect(lobby, 1);
    alice.join("Alice");
    let mut bob = TestClient::connect(lobby, 2);
    bob.join("Bob");

    // only an operator sends players away, and only those online
    bob.say(&format!("/transfer Alice {game}"));
    assert_eq!(
        bob.answer("You must"),
        "You must be an operator to use /transfer"
    );
    alice.say(&format!("/transfer Nobody {game}"));
    assert_eq!(alice.answer("Nobody"), "Nobody is not online");
    alice.say("/transfer Alice");
    assert_eq!(
        alice.answer("Usage"),
        "Usage: /transfer <player> <host:port>"
    );

    alice.say(&format!("/transfer alice {game}"));
    assert_eq!(alice.answer("Sending"), format!("Sending Alice to {game}"));
    let address = alice.wait_for("Transfer", |m| match m {
        ServerToClientMessage::Transfer { address, .. } => Some(address.clone()),
        _ => None,
    });
    assert_eq!(address, game.to_string());
    // Bob stays where he is
    for _ in 0..20 {
        bob.pump();
    }
    assert!(!bob
        .inbox
        .iter()
        .any(|m| matches!(m, ServerToClientMessage::Transfer { .. })));

    // the client leaves the first server and joins the second one at the address it was given
    alice.leave();
    let mut alice = TestClient::connect(address.parse().unwrap(), 1);
    alice.join("Alice");
    alice.say("/list");
    assert_eq!(alice.answer("1 player"), "1 player online: Alice");
}
