//! The budget of the mods: a mod that runs too long goes on, and the operators are warned; one
//! that panics or allocates too much is disabled, told to the operators, and the server goes on.
//! The probe pack (`fixtures/packs/probe`) misbehaves on demand: `/probe spin <turns>`,
//! `/probe panic`, `/probe alloc <MiB>`.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use bevy_renet::netcode::{ClientAuthentication, NetcodeClientTransport};
use bevy_renet::RenetClient;
use server::mods::{is_time_warning, testing, ModLimits, Mods};
use server::ServerWorldMap;
use shared::messages::{
    AuthRegisterRequest, ChatMessageRequest, ClientToServerMessage, ServerToClientMessage,
};
use shared::{
    game_message_to_payload, get_shared_renet_config, payload_to_game_message,
    ChannelResolvableExt, GameFolderPaths, GameServerConfig, ModSource, PROTOCOL_ID,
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

    fn wait_for_content(&mut self) {
        let start = Instant::now();
        while !self
            .inbox
            .iter()
            .any(|m| matches!(m, ServerToClientMessage::Content(_)))
        {
            assert!(start.elapsed() < WAIT_TIMEOUT, "the content never arrived");
            self.pump();
        }
    }

    /// The next chat message of the server, within `within`.
    fn wait_for_chat(&mut self, within: Duration) -> String {
        let start = Instant::now();
        loop {
            let found = self.inbox.iter().position(|m| {
                matches!(m, ServerToClientMessage::ChatMessage(message) if message.author == "Server")
            });
            if let Some(index) = found {
                let ServerToClientMessage::ChatMessage(message) = self.inbox.remove(index) else {
                    unreachable!()
                };
                return message.content;
            }
            assert!(
                start.elapsed() < within,
                "no chat message within {within:?}"
            );
            self.pump();
        }
    }

    fn chat(&mut self, line: &str) {
        self.send(ClientToServerMessage::ChatMessage(ChatMessageRequest {
            content: line.to_string(),
        }));
    }

    /// Sends `line`, and returns the answer.
    fn ask(&mut self, line: &str) -> String {
        self.chat(line);
        loop {
            let answer = self.wait_for_chat(WAIT_TIMEOUT);
            if !is_time_warning(&answer) {
                return answer;
            }
        }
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

/// The folder of the probe pack, with its built `gameplay.wasm`.
fn probe_folder() -> std::path::PathBuf {
    testing::fixture("probe", "gameplay.wasm")
        .parent()
        .unwrap()
        .to_path_buf()
}

/// The mods of the probe pack alone, under `limits`.
fn probe_mods(limits: ModLimits) -> Mods {
    let mut mods = Mods::start(None, limits);
    mods.load_pack("probe", &probe_folder()).unwrap();
    mods
}

#[test]
fn a_mod_over_its_budget_goes_on_and_the_operators_are_warned() {
    let tmp = tempfile::tempdir().unwrap();
    let paths = GameFolderPaths {
        game_folder_path: tmp.path().to_path_buf(),
        assets_folder_path: tmp.path().join("assets"),
    };
    // the content of the process is kept (`ContentSource::Initial`): the probe's mod alone
    let content = paths.assets_folder_path.join("content");
    std::fs::create_dir_all(content.join("rustcraft")).unwrap();
    testing::copy_mod("probe", &content);
    let socket =
        server::acquire_local_ephemeral_udp_socket(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
    let addr = socket.local_addr().unwrap();
    server::testing::generation_at_full_priority();
    let config = GameServerConfig {
        world_name: "slow".to_string(),
        is_solo: true,
        solo_host: None,
        saves: None,
        max_render_distance: 2,
        max_players: shared::MAX_PLAYERS,
        new_world: Default::default(),
        auth: Default::default(),
        content: Default::default(),
        mods: ModSource::Packs,
    };
    assert_eq!(ModLimits::default().tick_ms, 20);
    let server = thread::spawn(move || server::init(socket, config, paths).unwrap());
    let mut client = TestClient::join(addr, "slowpoke");
    assert_eq!(client.ask("/probe count"), "1");

    // a hundred million turns: a tenth of a second or more
    client.chat("/probe spin 100000000");
    // the warning of the tick and the answer, in either order, with maybe other warnings of a
    // loaded machine (its load) between them
    let (mut warning, mut answer) = (None, None);
    while warning.is_none() || answer.is_none() {
        let line = client.wait_for_chat(WAIT_TIMEOUT);
        if line.starts_with("Mod probe took ") {
            warning = Some(line);
        } else if !is_time_warning(&line) {
            answer = Some(line);
        }
    }
    let warning = warning.unwrap();
    assert!(
        warning.ends_with(" ms in a tick, over its 20 ms"),
        "{warning}"
    );
    assert_eq!(answer.unwrap(), "ok", "its answer");
    assert_eq!(client.ask("/probe count"), "3", "it still runs");
    client.exit(server);
}

#[test]
fn a_mod_that_panics_is_disabled_with_its_message() {
    let mut mods = probe_mods(ModLimits::default());
    let mut world_map = ServerWorldMap::default();

    mods.run_command("probe panic", 1, &mut world_map);

    assert!(mods.is_disabled("probe"));
    let notices = mods.take_notices();
    assert_eq!(notices.len(), 1, "{:?}", notices);
    assert!(notices[0].operators_only);
    assert!(
        notices[0].text.starts_with("Mod probe disabled: ")
            && notices[0].text.contains("probe panicked"),
        "{}",
        notices[0].text
    );
    // a disabled pack's commands are the game's to answer
    assert_eq!(mods.run_command("probe count", 1, &mut world_map), None);
    assert!(mods.command_names().is_empty());
}

#[test]
fn a_mod_cannot_allocate_past_its_memory() {
    let mut mods = probe_mods(ModLimits {
        gameplay_bytes: 8 << 20,
        ..Default::default()
    });
    let mut world_map = ServerWorldMap::default();
    assert_eq!(
        mods.run_command("probe alloc 1", 1, &mut world_map)
            .as_deref(),
        Some("ok")
    );

    mods.run_command("probe alloc 64", 1, &mut world_map);

    assert!(mods.is_disabled("probe"));
    let notices = mods.take_notices();
    assert!(
        notices[0].text.starts_with("Mod probe disabled: "),
        "{}",
        notices[0].text
    );
}
