//! The kinds of mobs a pack defines, through the probe pack (`fixtures/packs/probe`): its file
//! defines `probe_moth`, and `/probe spawn` makes one appear where the caller stands. The
//! client is sent the mob as of a pack kind, which the content it was sent names. The probe's
//! `think` sends each moth to the top of the nearest `probe_block`, and the engine flies it
//! there.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use bevy::math::Vec3;
use bevy_renet::netcode::{ClientAuthentication, NetcodeClientTransport};
use bevy_renet::RenetClient;
use server::mods::{is_time_warning, testing, ModLimits, Mods, THINK_INTERVAL};
use server::ServerWorldMap;
use shared::content::{install, Content};
use shared::messages::{
    AuthRegisterRequest, ChatMessageRequest, ClientToServerMessage, PlayerFrameInput,
    ServerToClientMessage,
};
use shared::{
    game_message_to_payload, get_shared_renet_config, payload_to_game_message,
    ChannelResolvableExt, ContentSource, GameFolderPaths, GameServerConfig, ModSource,
    PROTOCOL_HASH,
};

/// What a wait gives up after: a hang, never a loaded machine, is that slow
/// (`docs/how-to/run-the-tests.md`, "A loaded machine").
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);

struct TestClient {
    client: RenetClient,
    transport: NetcodeClientTransport,
    inbox: Vec<ServerToClientMessage>,
    players: server::testing::PlayerViews,
    mob_batches: shared::messages::mob::MobUnbatcher,
    last_pump: Instant,
    time_ms: u64,
}

impl TestClient {
    /// Connects, then joins as `username`; returns the content the server sent.
    fn join(server_addr: std::net::SocketAddr, username: &str) -> (Self, Content) {
        let authentication = ClientAuthentication::Unsecure {
            server_addr,
            client_id: 7,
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
            players: server::testing::PlayerViews::new(7),
            mob_batches: Default::default(),
            last_pump: Instant::now(),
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
        let content = client.wait_for("the content", |m| match m {
            ServerToClientMessage::Content(content) => Some(content.clone()),
            _ => None,
        });
        (client, content)
    }

    fn pump(&mut self) {
        let dt = self.last_pump.elapsed();
        self.last_pump = Instant::now();
        self.client.update(dt);
        if self.transport.update(dt, &mut self.client).is_ok() {
            for channel in server::testing::STC_READ_ORDER {
                while let Some(payload) = self.client.receive_message(channel) {
                    let message: ServerToClientMessage = payload_to_game_message(&payload).unwrap();
                    self.players.read(&message);
                    self.inbox.extend(self.mob_batches.unbatch(message));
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
        self.wait_for("the answer", |m| match m {
            ServerToClientMessage::ChatMessage(message)
                if message.author == "Server" && !is_time_warning(&message.content) =>
            {
                Some(message.content.clone())
            }
            _ => None,
        })
    }

    /// The chat messages of the server, until one accepted by `pick`.
    fn wait_for_chat(&mut self, what: &str, pick: impl Fn(&str) -> bool) -> String {
        self.wait_for(what, |m| match m {
            ServerToClientMessage::ChatMessage(message)
                if message.author == "Server" && pick(&message.content) =>
            {
                Some(message.content.clone())
            }
            _ => None,
        })
    }

    /// Takes the updates of mobs of pack kinds out of the inbox: the last position they gave,
    /// if any.
    fn take_moth_positions(&mut self) -> Vec<Vec3> {
        let mut positions = Vec::new();
        self.inbox.retain(|m| match m {
            ServerToClientMessage::MobUpdate(update) if update.mob.kind.is_scripted() => {
                positions.push(update.mob.position);
                false
            }
            _ => true,
        });
        positions
    }

    /// Pumps for `time`, then returns the positions of the moth sent meanwhile.
    fn moth_positions_for(&mut self, time: Duration) -> Vec<Vec3> {
        let start = Instant::now();
        let mut positions = self.take_moth_positions();
        while start.elapsed() < time {
            self.pump();
            positions.extend(self.take_moth_positions());
        }
        positions
    }

    /// The calls of the probe's `think` so far, and the server's tick.
    fn thinks(&mut self) -> (u32, u64) {
        let answer = self.ask("/probe thinks");
        let mut words = answer.split(' ').map(|word| word.parse::<u64>().unwrap());
        (words.next().unwrap() as u32, words.next().unwrap())
    }

    /// Clears a box of air from the block of the player 8 blocks toward +x, puts a
    /// `probe_block` in it 6 blocks away and a block up, and returns the centre of that block.
    fn place_probe_block(&mut self) -> Vec3 {
        let at: Vec<i32> = self
            .ask("/probe where")
            .split(' ')
            .map(|word| word.parse().unwrap())
            .collect();
        assert_eq!(self.ask("/probe fill 0 0 -2 8 4 2 air"), "ok");
        let (x, y, z) = (at[0] + 6, at[1] + 1, at[2]);
        assert_eq!(
            self.ask(&format!("/probe set {x} {y} {z} probe_block")),
            "ok"
        );
        Vec3::new(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5)
    }

    /// Lets the player fall to the ground, its chunk loaded. The server holds a player still
    /// while the chunks under it are not there yet (`is_terrain_loaded`), which a loaded machine
    /// generates late: the inputs go again until the player stands.
    fn land(&mut self) {
        let start = Instant::now();
        loop {
            let inputs: Vec<PlayerFrameInput> = (0..40)
                .map(|_| {
                    self.time_ms += 1;
                    PlayerFrameInput {
                        time_ms: self.time_ms,
                        delta_ms: 100,
                        ..Default::default()
                    }
                })
                .collect();
            self.send(ClientToServerMessage::PlayerInputs(inputs));
            let landed = self.time_ms;
            let on_ground = self.wait_for_player("the player on the ground", |m| match m {
                update if update.last_ack_time == landed => Some(update.movement.on_ground),
                _ => None,
            });
            if on_ground {
                return;
            }
            assert!(
                start.elapsed() < WAIT_TIMEOUT,
                "the player never stood on the ground"
            );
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

/// A temporary game folder whose assets hold the content files of the game and the probe pack.
fn game_folder() -> (tempfile::TempDir, GameFolderPaths) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = GameFolderPaths {
        game_folder_path: tmp.path().to_path_buf(),
        assets_folder_path: tmp.path().join("assets"),
    };
    let content = paths.assets_folder_path.join("content");
    let base = content.join("rustcraft");
    std::fs::create_dir_all(&base).unwrap();
    let game = shared::paths::source_assets().join("content/rustcraft");
    for entry in std::fs::read_dir(game).unwrap() {
        let path = entry.unwrap().path();
        std::fs::copy(&path, base.join(path.file_name().unwrap())).unwrap();
    }
    testing::copy_pack("probe", &content);
    (tmp, paths)
}

/// Starts a solo server of `paths`, which reads its content files and runs its packs' mods.
fn start_server(paths: &GameFolderPaths) -> (std::net::SocketAddr, thread::JoinHandle<()>) {
    let socket =
        server::acquire_local_ephemeral_udp_socket(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
    let addr = socket.local_addr().unwrap();
    server::testing::generation_at_full_priority();
    let config = GameServerConfig {
        world_name: "moths".to_string(),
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
fn a_mob_a_mod_spawns_reaches_the_client_as_of_its_pack_kind() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let (mut client, content) = TestClient::join(addr, "prober");
    let moth = content
        .mob_named("probe_moth")
        .expect("the content sent names the pack's kind");
    assert!(moth.is_scripted());
    client.land();

    assert_eq!(client.ask("/probe spawn"), "ok");

    let kind = client.wait_for("the moth", |m| match m {
        ServerToClientMessage::MobUpdate(update) if update.mob.kind.is_scripted() => {
            Some(update.mob.kind)
        }
        _ => None,
    });
    assert_eq!(kind, moth);
    assert_eq!(content.mob_names[kind.index()], "probe_moth");
    assert!(content.mob(kind).flies);
    client.exit(server);
}

/// A mod tames a mob of its pack for a player (`mobs::tame`), which then is its owner
/// (`mobs::owner`), sent to the client; the probe moth, a flying mount (`mount: true`), then
/// seats its owner (`mobs::ride`). Untamed, it has no owner and seats no one; a wild mob seats
/// no one either. `players::held` reads the main hand.
#[test]
fn a_mod_tames_a_mob_of_its_pack_which_its_owner_then_rides() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let (mut client, _content) = TestClient::join(addr, "tamer");
    client.land();
    assert_eq!(client.ask("/probe tame"), "no moth");
    assert_eq!(client.ask("/probe held"), "none");
    assert_eq!(client.ask("/probe spawn"), "ok");
    assert_eq!(client.ask("/probe owner"), "none");
    assert_eq!(
        client.ask("/probe ride"),
        "false",
        "a wild moth seats no one"
    );
    assert_eq!(client.ask("/probe tame"), "true");
    assert_eq!(client.ask("/probe owner"), "tamer");
    client.wait_for("the tamed moth", |m| match m {
        ServerToClientMessage::MobUpdate(update)
            if update.mob.kind.is_scripted() && update.mob.owner.as_deref() == Some("tamer") =>
        {
            Some(())
        }
        _ => None,
    });
    assert_eq!(client.ask("/probe ride"), "true");
    assert_eq!(client.ask("/probe untame"), "true");
    assert_eq!(client.ask("/probe owner"), "none");
    client.exit(server);
}

#[test]
fn the_mod_thinks_five_times_a_second_and_the_engine_moves_the_mob() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let (mut client, _) = TestClient::join(addr, "prober");
    client.land();
    let block = client.place_probe_block();

    assert_eq!(client.ask("/probe spawn"), "ok");

    let start = Instant::now();
    let mut nearest = f32::MAX;
    while nearest > 1.5 {
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "the moth came no nearer than {nearest} to {block}"
        );
        client.pump();
        for at in client.take_moth_positions() {
            nearest = nearest.min(at.distance(block));
        }
    }

    // 40 ticks, 2 seconds: 10 calls, give or take those of the edges
    let (calls, tick) = client.thinks();
    let (later_calls, later) = loop {
        let (later_calls, later) = client.thinks();
        if later >= tick + 40 {
            break (later_calls, later);
        }
    };
    let made = later_calls - calls;
    assert!(
        (8..=12).contains(&made),
        "{made} calls in {} ticks",
        later - tick
    );
    client.exit(server);
}

#[test]
fn the_mobs_of_a_disabled_pack_stand() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let (mut client, _) = TestClient::join(addr, "prober");
    client.land();
    let block = client.place_probe_block();
    assert_eq!(client.ask("/probe spawn"), "ok");
    client.send(ClientToServerMessage::ChatMessage(ChatMessageRequest {
        content: "/probe panic".to_string(),
    }));
    client.wait_for_chat("the pack disabled", |text| {
        text.starts_with("Mod probe disabled: ")
    });

    // within a think, it was told to stand
    let positions = client.moth_positions_for(Duration::from_millis(500));
    let mut settled = *positions.last().expect("the moth was sent");
    let later = client.moth_positions_for(Duration::from_millis(1500));
    if let Some(&last) = later.last() {
        assert!(last.distance(settled) < 0.01, "{settled} then {last}");
        settled = last;
    }
    assert!(settled.distance(block) > 3.0, "it flew on to {settled}");
    client.exit(server);
}

/// What `think` costs, the call into the mod and back, for 1, 100 and 1000 moths of one kind:
/// the probe told to keep what each does (`/probe quiet`), so that nothing else is measured.
/// `cargo test --release -p server --test it -- --ignored --nocapture mods_mobs::think_costs`.
#[test]
#[ignore]
fn think_costs() {
    let (_tmp, paths) = game_folder();
    let content = paths.assets_folder_path.join("content");
    let (loaded, ..) = Content::load_packs(&content.join("rustcraft"), None).unwrap();
    let moth = loaded.mob_named("probe_moth").unwrap();
    install(loaded);
    let unbounded = ModLimits {
        tick_ms: 1_000_000,
        ..Default::default()
    };
    let mut mods = Mods::start(Some(&content), unbounded);
    let mut world_map = ServerWorldMap {
        chunks: shared::world::ChunkMap::with_loaded_region(
            bevy::math::IVec3::splat(-16),
            bevy::math::IVec3::splat(47),
        ),
        ..Default::default()
    };
    assert_eq!(
        mods.run_command("probe quiet", 1, &mut world_map)
            .as_deref(),
        Some("ok")
    );
    let mut now = 0;
    for count in [1u128, 100, 1000] {
        world_map.mobs = (0..count)
            .map(|i| {
                let at = Vec3::new(
                    (i % 32) as f32,
                    8.0 + (i / 32 % 32) as f32,
                    (i / 1024) as f32,
                );
                (i, shared::world::ServerMob::new(moth, at))
            })
            .collect();
        let calls = 200;
        let start = Instant::now();
        for _ in 0..calls {
            mods.think(now, &mut world_map);
            now += THINK_INTERVAL;
        }
        let each = start.elapsed() / calls;
        println!("think for {count} moths: {each:?} a call");
    }
    assert!(!mods.is_disabled("probe"));
}
