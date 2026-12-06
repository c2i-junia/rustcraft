//! The reload of the mods, through a real server: a solo server that watches a temporary assets
//! folder holding the content files of the game and the probe pack (`fixtures/packs/probe`).
//! A test puts another build of the probe in place of its `gameplay.wasm`, as
//! `scripts/build-mods.sh` does, and the server loads it with the state of the one it replaces.
//! The state is also kept with the world, across a restart.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use bevy_renet::netcode::{ClientAuthentication, NetcodeClientTransport};
use bevy_renet::RenetClient;
use server::mods::{is_time_warning, testing};
use shared::messages::{
    AuthRegisterRequest, ChatMessageRequest, ClientToServerMessage, ServerToClientMessage,
};
use shared::{
    game_message_to_payload, get_shared_renet_config, payload_to_game_message,
    ChannelResolvableExt, ContentSource, GameFolderPaths, GameServerConfig, ModSource, PROTOCOL_ID,
    STC_AUTH_CHANNEL, STC_CHUNK_DATA_CHANNEL, STC_MOB_MOTION_CHANNEL, STC_STANDARD_CHANNEL,
};

/// What a wait gives up after: a hang, never a loaded machine, is that slow (`docs/TESTING.md`).
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);

/// How long a saved `.wasm` may take to be running: the watcher, its 200 ms of settling, a
/// compile and the tick.
const RELOAD_TIMEOUT: Duration = Duration::from_secs(60);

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
        client.wait_for("the content", WAIT_TIMEOUT, |m| {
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

    /// Pumps until a message accepted by `pick` arrives within `within`, and removes it from
    /// the inbox.
    fn wait_for<T>(
        &mut self,
        what: &str,
        within: Duration,
        mut pick: impl FnMut(&ServerToClientMessage) -> Option<T>,
    ) -> T {
        let start = Instant::now();
        loop {
            if let Some(index) = self.inbox.iter().position(|m| pick(m).is_some()) {
                return pick(&self.inbox.remove(index)).unwrap();
            }
            assert!(start.elapsed() < within, "no {what} within {within:?}");
            self.pump();
        }
    }

    /// The first chat message of the server that `accept` takes, within `within`.
    fn wait_for_chat(&mut self, within: Duration, accept: impl Fn(&str) -> bool) -> String {
        self.wait_for("such chat message of the server", within, |m| match m {
            ServerToClientMessage::ChatMessage(message)
                if message.author == "Server" && accept(&message.content) =>
            {
                Some(message.content.clone())
            }
            _ => None,
        })
    }

    /// Sends `line`, and returns the answer: the next chat message of the server, those that
    /// came before it left aside.
    fn ask(&mut self, line: &str) -> String {
        self.inbox
            .retain(|m| !matches!(m, ServerToClientMessage::ChatMessage(_)));
        self.send(ClientToServerMessage::ChatMessage(ChatMessageRequest {
            content: line.to_string(),
        }));
        self.wait_for_chat(WAIT_TIMEOUT, |line| !is_time_warning(line))
    }

    /// Leaves, which saves the world and stops the solo server.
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
/// and the folder of the probe in it.
fn game_folder() -> (tempfile::TempDir, GameFolderPaths, PathBuf) {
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
    (tmp, paths, content.join("probe"))
}

/// Starts a solo server of `paths`, which watches its content files and runs its packs' mods.
fn start_server(paths: &GameFolderPaths) -> (std::net::SocketAddr, thread::JoinHandle<()>) {
    let socket =
        server::acquire_local_ephemeral_udp_socket(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
    let addr = socket.local_addr().unwrap();
    server::testing::generation_at_full_priority();
    let config = GameServerConfig {
        world_name: "reloaded".to_string(),
        is_solo: true,
        solo_host: None,
        saves: None,
        max_render_distance: 2,
        max_players: shared::MAX_PLAYERS,
        new_world: Default::default(),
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

/// Puts `bytes` in place of the `gameplay.wasm` of `pack` at once, as `build-mods.sh` does:
/// written aside, then renamed.
fn replace_wasm(pack: &Path, bytes: &[u8]) {
    let tmp = pack.join("gameplay.wasm.tmp");
    std::fs::write(&tmp, bytes).unwrap();
    std::fs::rename(&tmp, pack.join("gameplay.wasm")).unwrap();
}

/// The bytes of the build `file` of the probe.
fn build(file: &str) -> Vec<u8> {
    std::fs::read(testing::fixture("probe", file)).unwrap()
}

fn reloaded(line: &str) -> bool {
    line == "Mod probe reloaded"
}

#[test]
fn a_new_wasm_replaces_the_old_and_keeps_its_state() {
    let (_tmp, paths, probe) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    for count in 1..=3 {
        assert_eq!(client.ask("/probe count"), count.to_string());
    }
    assert_eq!(client.ask("/probe version"), "1");

    replace_wasm(&probe, &build("gameplay_v2.wasm"));

    client.wait_for_chat(RELOAD_TIMEOUT, reloaded);
    assert_eq!(client.ask("/probe version"), "2");
    assert_eq!(client.ask("/probe count"), "4");
    client.exit(server);
}

#[test]
fn a_broken_wasm_keeps_the_old_instance() {
    let (_tmp, paths, probe) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    assert_eq!(client.ask("/probe count"), "1");

    // saved half-written, then something that is no component at all
    let v2 = build("gameplay_v2.wasm");
    for broken in [&v2[..v2.len() / 2], &[0x5a; 100][..]] {
        std::fs::write(probe.join("gameplay.wasm"), broken).unwrap();
        let told = client.wait_for_chat(RELOAD_TIMEOUT, |line| line.starts_with("Mod probe"));
        assert!(told.starts_with("Mod probe not reloaded: "), "{told}");
    }

    assert_eq!(client.ask("/probe version"), "1");
    assert_eq!(client.ask("/probe count"), "2");
    client.exit(server);
}

#[test]
fn a_state_the_new_mod_cannot_read_is_dropped_not_fatal() {
    let (_tmp, paths, probe) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    assert_eq!(client.ask("/probe count"), "1");
    assert_eq!(client.ask("/probe count"), "2");

    replace_wasm(&probe, &build("gameplay_v3.wasm"));

    let warning = client.wait_for_chat(RELOAD_TIMEOUT, |line| line.starts_with("Mod probe: "));
    assert!(
        warning.starts_with("Mod probe: the state was dropped: it does not decode"),
        "{warning}"
    );
    client.wait_for_chat(RELOAD_TIMEOUT, reloaded);
    assert_eq!(client.ask("/probe version"), "3");
    assert_eq!(client.ask("/probe count"), "1", "from init");
    client.exit(server);
}

#[test]
fn the_state_survives_a_restart_of_the_server() {
    let (_tmp, paths, _) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    assert_eq!(client.ask("/probe count"), "1");
    assert_eq!(client.ask("/probe count"), "2");
    client.exit(server);
    let state = paths
        .game_folder_path
        .join("saves/reloaded/mods/probe.state");
    assert!(state.is_file(), "{} is saved", state.display());

    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    assert_eq!(client.ask("/probe count"), "3");
    client.exit(server);
}

#[test]
fn a_disabled_mod_starts_again_on_reload() {
    let (_tmp, paths, _) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    assert_eq!(client.ask("/probe count"), "1");
    let told = client.ask("/probe panic");
    assert!(told.starts_with("Mod probe disabled: "), "{told}");

    client.ask("/reload");

    client.wait_for_chat(RELOAD_TIMEOUT, reloaded);
    assert_eq!(
        client.ask("/probe count"),
        "1",
        "from init, without its state"
    );
    client.exit(server);
}

/// The mods of a folder holding the probe pack alone, the folder of the probe, and a world.
fn probe_mods() -> (
    tempfile::TempDir,
    server::mods::Mods,
    PathBuf,
    server::ServerWorldMap,
) {
    let tmp = tempfile::tempdir().unwrap();
    testing::copy_mod("probe", tmp.path());
    let mods = server::mods::Mods::start(Some(tmp.path()), Default::default());
    let probe = tmp.path().join("probe");
    (tmp, mods, probe, Default::default())
}

/// A `save-state` that fails leaves an instance that cannot be entered again: the mod is
/// disabled with the reason, on a reload as on a save of the world.
#[test]
fn a_mod_whose_save_state_fails_is_disabled_with_its_reason() {
    for on_reload in [true, false] {
        let (_tmp, mut mods, probe, mut world_map) = probe_mods();
        let answer = mods.run_command("probe panic-on-save", 1, &mut world_map);
        assert_eq!(answer.as_deref(), Some("ok"));

        if on_reload {
            replace_wasm(&probe, &build("gameplay_v2.wasm"));
            mods.reload_all(&mut world_map);
        } else {
            assert!(mods.save_states(&mut world_map).is_empty());
        }

        let told: Vec<String> = mods.take_notices().into_iter().map(|n| n.text).collect();
        let disabled = "Mod probe disabled: its save-state failed: probe panicked in save";
        assert!(told.iter().any(|t| t.starts_with(disabled)), "{told:?}");
        if on_reload {
            let not_reloaded = "Mod probe not reloaded: its save-state failed: ";
            assert!(told.iter().any(|t| t.starts_with(not_reloaded)), "{told:?}");
        }
        assert_eq!(told.len(), 1 + on_reload as usize, "{told:?}");
        assert!(mods.is_disabled("probe"));
        assert!(
            mods.save_states(&mut world_map).is_empty(),
            "not called again"
        );
        assert!(mods.take_notices().is_empty());
    }
}

/// A saved `.wasm` starts a disabled mod again only when it is its own and changed, while
/// `/reload` starts it again whatever changed.
#[test]
fn a_disabled_mod_starts_again_on_a_save_of_its_own_wasm_alone() {
    let (_tmp, mut mods, probe, mut world_map) = probe_mods();
    let disable = |mods: &mut server::mods::Mods, world_map: &mut server::ServerWorldMap| {
        mods.run_command("probe panic", 1, world_map);
        assert!(mods.is_disabled("probe"));
        mods.take_notices();
    };
    disable(&mut mods, &mut world_map);

    // a `.wasm` of another pack, or this one saved with the same bytes
    mods.reload_saved(&mut world_map);
    assert!(mods.is_disabled("probe"), "not started again");
    assert!(mods.take_notices().is_empty());

    replace_wasm(&probe, &build("gameplay_v2.wasm"));
    mods.reload_saved(&mut world_map);
    assert!(!mods.is_disabled("probe"));
    let told: Vec<String> = mods.take_notices().into_iter().map(|n| n.text).collect();
    assert_eq!(told, ["Mod probe reloaded"]);

    disable(&mut mods, &mut world_map);
    mods.reload_all(&mut world_map);
    assert!(!mods.is_disabled("probe"), "/reload starts it again");
}

#[test]
fn a_network_pack_on_the_bench_is_swapped_when_saved() {
    let (_tmp, paths, probe) = game_folder();
    // the probe as the game of the bench: a network pack, beside the content
    std::fs::remove_dir_all(&probe).unwrap();
    let network = paths.assets_folder_path.join("network");
    testing::copy_mod("probe", &network);
    let socket =
        server::acquire_local_ephemeral_udp_socket(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
    let addr = socket.local_addr().unwrap();
    server::testing::generation_at_full_priority();
    let config = GameServerConfig {
        world_name: "solo".to_string(),
        is_solo: true,
        solo_host: None,
        saves: None,
        max_render_distance: 2,
        max_players: shared::MAX_PLAYERS,
        new_world: Default::default(),
        auth: Default::default(),
        content: ContentSource::WatchedFiles,
        mods: ModSource::Packs,
    };
    let server = thread::spawn(move || server::bench::run(socket, config, paths, "probe").unwrap());
    let mut client = TestClient::join(addr, "prober");
    for count in 1..=2 {
        assert_eq!(client.ask("/probe count"), count.to_string());
    }

    replace_wasm(&network.join("probe"), &build("gameplay_v2.wasm"));

    client.wait_for_chat(RELOAD_TIMEOUT, reloaded);
    assert_eq!(client.ask("/probe version"), "2");
    assert_eq!(client.ask("/probe count"), "3");
    client.exit(server);
}
