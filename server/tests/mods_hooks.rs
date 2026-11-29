//! The hooks of the mods: the right clicks on a `Scripted` block, the random ticks of a block, a
//! timer and a place of `/locate`, through the probe pack (`fixtures/packs/probe`). Its mod takes
//! a stone from a player who clicks `probe_seal` holding one and removes the seal, turns the
//! torches its random ticks land on into `probe_block`, counts its timer every 20 ticks and finds
//! the place `probe` at (123, 64, -45), and `/probe show` shows a title and plays a sound. Every test installs the same content (the game's and
//! `probe.ron`), so that they can share their process.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use bevy::math::{IVec3, Vec3};
use bevy::transform::components::Transform;
use bevy_renet::netcode::{ClientAuthentication, NetcodeClientTransport};
use bevy_renet::RenetClient;
use server::mods::{reserved_of, testing, Mods};
use server::{ServerWorldMap, WorldGenerator};
use shared::content::{install, Content};
use shared::messages::{
    AuthRegisterRequest, ChatMessageRequest, ClientToServerMessage, NetworkAction,
    PlayerFrameInput, ServerToClientMessage,
};
use shared::players::blocks::UsedBlock;
use shared::players::Player;
use shared::world::depths::Underground;
use shared::world::{
    lair, raycast, Biomes, BlockData, BlockDirection, BlockId, ChunkMap, FaceDirectionExt, ItemId,
    RaycastResponse, TerrainNoises, WorldGenSettings,
};
use shared::{
    game_message_to_payload, get_shared_renet_config, payload_to_game_message,
    ChannelResolvableExt, ContentSource, GameFolderPaths, GameServerConfig, ModSource,
    NewWorldSettings, PROTOCOL_ID, STC_AUTH_CHANNEL, STC_CHUNK_DATA_CHANNEL,
    STC_MOB_MOTION_CHANNEL, STC_STANDARD_CHANNEL,
};

const WAIT_TIMEOUT: Duration = Duration::from_secs(20);

struct TestClient {
    client: RenetClient,
    transport: NetcodeClientTransport,
    inbox: Vec<ServerToClientMessage>,
    last_pump: Instant,
    /// The chunks the server sent, kept up to date by its updates.
    world: ChunkMap,
    /// The time of the last input sent.
    time_ms: u64,
}

impl TestClient {
    /// Connects, then joins as `username`, once sent the content.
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
            },
        ));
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
                STC_MOB_MOTION_CHANNEL,
                STC_CHUNK_DATA_CHANNEL,
                STC_AUTH_CHANNEL,
            ] {
                while let Some(payload) = self.client.receive_message(channel) {
                    let message: ServerToClientMessage = payload_to_game_message(&payload).unwrap();
                    self.apply_to_world(&message);
                    self.inbox.extend(message.unbatched());
                }
            }
            let _ = self.transport.send_packets(&mut self.client);
        }
        thread::sleep(Duration::from_millis(5));
    }

    fn apply_to_world(&mut self, message: &ServerToClientMessage) {
        match message {
            ServerToClientMessage::WorldUpdate(update) => {
                for (pos, chunk) in &update.new_map {
                    self.world.insert_chunk(*pos, chunk.clone());
                }
            }
            ServerToClientMessage::BlockUpdates(updates) => {
                for update in updates {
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

    /// Pumps until `done` holds of the world the client was sent.
    fn wait_for_world(&mut self, what: &str, done: impl Fn(&ChunkMap) -> bool) {
        let start = Instant::now();
        while !done(&self.world) {
            assert!(
                start.elapsed() < WAIT_TIMEOUT,
                "timed out waiting for {what}"
            );
            self.pump();
        }
    }

    /// The next chat message of the server: the answers to the commands, and the notices.
    fn wait_for_chat(&mut self) -> String {
        self.wait_for("a chat message of the server", |m| match m {
            ServerToClientMessage::ChatMessage(message) if message.author == "Server" => {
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

    /// Sends `inputs`, one after the other, and returns the time of the last.
    fn input(&mut self, inputs: impl IntoIterator<Item = PlayerFrameInput>) -> u64 {
        let inputs: Vec<PlayerFrameInput> = inputs
            .into_iter()
            .map(|input| {
                self.time_ms += 1;
                PlayerFrameInput {
                    time_ms: self.time_ms,
                    ..input
                }
            })
            .collect();
        self.send(ClientToServerMessage::PlayerInputs(inputs));
        self.time_ms
    }

    /// How many stones the inventory holds, as the server tells the player once it applied its
    /// input of `time_ms`.
    fn stones_after(&mut self, time_ms: u64) -> u32 {
        self.wait_for("the inventory", |m| match m {
            ServerToClientMessage::PlayerUpdate(update) if update.last_ack_time >= time_ms => {
                let inventory = update.inventory.as_ref()?;
                Some(
                    inventory
                        .inner
                        .values()
                        .filter(|stack| stack.item_id == ItemId::Stone)
                        .map(|stack| stack.nb)
                        .sum(),
                )
            }
            _ => None,
        })
    }

    /// Lands the player, gives it two stones and puts a seal in the ground two blocks ahead of
    /// it. Returns the seal, as the camera that looks at it aims at it.
    fn seal_ahead(&mut self) -> (RaycastResponse, Transform) {
        assert_eq!(self.ask("/give stone 2"), "Gave 2 Stone");
        let landed = self.input((0..40).map(|_| PlayerFrameInput {
            delta_ms: 100,
            ..Default::default()
        }));
        let position = self.wait_for("the player on the ground", |m| match m {
            ServerToClientMessage::PlayerUpdate(update) if update.last_ack_time == landed => {
                Some(update.movement.position)
            }
            _ => None,
        });
        let camera = Transform::from_translation(position)
            .looking_at(position + Vec3::new(0., -1.6, -2.), Vec3::Y);
        let start = Instant::now();
        let ground = loop {
            if let Some(hit) = raycast::raycast(&self.world, &camera, &position, Default::default())
            {
                break hit;
            }
            assert!(start.elapsed() < WAIT_TIMEOUT, "the ground never arrived");
            self.pump();
        };
        let at = ground.position;
        let set = format!("/probe set {} {} {} probe_seal", at.x, at.y, at.z);
        assert_eq!(self.ask(&set), "ok");
        let seal = BlockId::from_name("probe_seal").expect("the probe pack's seal");
        self.wait_for_world("the seal", |world| {
            world.get_block(at).map(|block| block.id) == Some(seal)
        });
        (ground, camera)
    }

    /// A right click with the camera `camera`, slot 0 selected, then its release. Returns the
    /// time of the click.
    fn right_click(&mut self, camera: Transform) -> u64 {
        let click = self.input([PlayerFrameInput {
            delta_ms: 16,
            inputs: [NetworkAction::RightClick].into(),
            camera,
            hotbar_slot: 0,
            ..Default::default()
        }]);
        self.input([PlayerFrameInput {
            delta_ms: 16,
            camera,
            ..Default::default()
        }]);
        click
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
    let game = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/content/rustcraft");
    for entry in std::fs::read_dir(game).unwrap() {
        let path = entry.unwrap().path();
        std::fs::copy(&path, base.join(path.file_name().unwrap())).unwrap();
    }
    testing::copy_pack("probe", &content);
    (tmp, paths)
}

/// Starts a solo server of `paths`, which reads its content files and runs its packs' mods.
fn start_server(paths: &GameFolderPaths) -> (std::net::SocketAddr, thread::JoinHandle<()>) {
    start_server_with(paths, Default::default())
}

/// `start_server`, whose world is new as `new_world` says.
fn start_server_with(
    paths: &GameFolderPaths,
    new_world: NewWorldSettings,
) -> (std::net::SocketAddr, thread::JoinHandle<()>) {
    let socket =
        server::acquire_local_ephemeral_udp_socket(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
    let addr = socket.local_addr().unwrap();
    let config = GameServerConfig {
        world_name: "hooked".to_string(),
        is_solo: true,
        saves: None,
        max_render_distance: 2,
        max_players: shared::MAX_PLAYERS,
        new_world,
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

/// A game folder of `game_folder` whose probe pack has its `worldgen.wasm` too.
fn game_folder_with_worldgen() -> (tempfile::TempDir, GameFolderPaths) {
    let (tmp, paths) = game_folder();
    let probe = paths.assets_folder_path.join("content").join("probe");
    std::fs::copy(
        testing::fixture("probe", "worldgen.wasm"),
        probe.join("worldgen.wasm"),
    )
    .unwrap();
    (tmp, paths)
}

/// The server loads its worldgen mods when it starts, before it answers a join: the first
/// player, who has sent no input yet, is sent the sky well of the probe's worldgen, which says
/// the columns of `x` and `z` in `0..16` lie at -100.
#[test]
fn the_first_join_answer_carries_the_sky_wells() {
    let (_tmp, paths) = game_folder_with_worldgen();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");

    let wells = client.wait_for("the answer to the join", |m| match m {
        ServerToClientMessage::AuthRegisterResponse(answer) => Some(answer.sky_wells.clone()),
        _ => None,
    });

    assert_eq!(wells.len(), 1);
    assert_eq!(wells[0].surface(4, 12), Some(-100));
    client.exit(server);
}

/// The `init` of a gameplay mod reads the ground of the world, before the generator exists:
/// its seed, and the box of its lair, the same as its worldgen reads (`reserved_of`).
#[test]
fn a_gameplay_mod_reads_the_ground_of_the_world_from_its_init() {
    let (_tmp, paths) = game_folder_with_worldgen();
    let settings = WorldGenSettings::default();
    assert!(settings.dungeons && settings.deep);
    let (addr, server) = start_server_with(
        &paths,
        NewWorldSettings {
            seed: Some(7),
            generation: Some(settings.clone()),
            ..Default::default()
        },
    );
    let mut client = TestClient::join(addr, "prober");

    let answer = client.ask("/probe ground");

    let centre = lair::centre(7, &TerrainNoises::new(7), Underground::Deep);
    let (min, max) = (centre - IVec3::splat(36), centre + IVec3::new(36, 18, 36));
    let expected = format!(
        "7 1 {} {} {} {} {} {}",
        min.x, min.y, min.z, max.x, max.y, max.z
    );
    assert_eq!(answer, expected);
    let generator = WorldGenerator::with(7, &settings, Biomes::vanilla());
    assert_eq!(reserved_of(&generator), [(min, max)]);
    client.exit(server);
}

#[test]
fn a_click_on_a_scripted_block_runs_the_hook_and_the_client_sees_the_result() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    let (seal, camera) = client.seal_ahead();

    let click = client.right_click(camera);

    client.wait_for_world("the seal removed", |world| {
        world.get_block(seal.position).is_none()
    });
    assert_eq!(client.stones_after(click), 1, "the hook took one");
    assert_eq!(
        client.world.get_block(seal.position + seal.face.to_ivec3()),
        None,
        "nothing was placed against the seal"
    );
    client.exit(server);
}

#[test]
fn a_click_on_a_scripted_block_of_a_disabled_pack_does_nothing() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    let (seal, camera) = client.seal_ahead();
    client.send(ClientToServerMessage::ChatMessage(ChatMessageRequest {
        content: "/probe panic".to_string(),
    }));
    let notice = client.wait_for_chat();
    assert!(notice.starts_with("Mod probe disabled: "), "{notice}");

    let click = client.right_click(camera);

    assert_eq!(client.stones_after(click), 2, "the click took nothing");
    // a round trip later, nothing came of it either
    assert!(!client.ask("/list").is_empty());
    let seal_id = BlockId::from_name("probe_seal").unwrap();
    assert_eq!(
        client.world.get_block(seal.position).map(|block| block.id),
        Some(seal_id)
    );
    assert_eq!(
        client.world.get_block(seal.position + seal.face.to_ivec3()),
        None,
        "the click was taken: nothing was placed against the seal"
    );
    client.exit(server);
}

#[test]
fn locate_of_a_mod_place_answers_like_the_games() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");

    let answer = client.ask("/locate probe");

    assert!(
        answer.starts_with("The nearest probe is at 123 64 -45, "),
        "{answer}"
    );
    assert!(answer.ends_with(" blocks away"), "{answer}");
    assert!(
        client.ask("/locate nowhere").starts_with("Usage: /locate"),
        "a place no mod has is the game's usage"
    );
    client.exit(server);
}

#[test]
fn probe_show_sends_a_title_to_the_player_and_a_sound_where_it_is() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    let landed = client.input((0..40).map(|_| PlayerFrameInput {
        delta_ms: 100,
        ..Default::default()
    }));
    let position = client.wait_for("the player on the ground", |m| match m {
        ServerToClientMessage::PlayerUpdate(update) if update.last_ack_time == landed => {
            Some(update.movement.position)
        }
        _ => None,
    });

    assert_eq!(client.ask("/probe show"), "ok");

    let (title, subtitle) = client.wait_for("the title", |m| match m {
        ServerToClientMessage::ModTitle { title, subtitle } => {
            Some((title.clone(), subtitle.clone()))
        }
        _ => None,
    });
    assert_eq!((title.as_str(), subtitle.as_str()), ("Probe", "sub"));
    let (name, at, volume) = client.wait_for("the sound", |m| match m {
        ServerToClientMessage::ModSound { name, at, volume } => Some((name.clone(), *at, *volume)),
        _ => None,
    });
    assert_eq!(name, "ui/depth");
    assert!(at.distance(position) < 0.01, "{at} is not {position}");
    assert_eq!(volume, 1.0);
    client.exit(server);
}

#[test]
fn the_players_are_told_the_commands_of_the_mods_when_a_pack_is_disabled() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    client.send(ClientToServerMessage::ChatMessage(ChatMessageRequest {
        content: "/probe panic".to_string(),
    }));

    let commands = client.wait_for("the commands of the mods", |m| match m {
        ServerToClientMessage::ModCommands(names) => Some(names.commands.clone()),
        _ => None,
    });

    assert!(commands.is_empty(), "{commands:?}");
    client.exit(server);
}

/// The content of the game and the probe pack installed, as the servers of the other tests
/// install it, the probe's mod loaded on it, and a world of 8 chunks with a player at
/// (1.5, 2.2, 3.5).
fn probe_and_world() -> (tempfile::TempDir, Mods, ServerWorldMap) {
    let (tmp, paths) = game_folder();
    let content = paths.assets_folder_path.join("content");
    let (loaded, ..) = Content::load_packs(&content.join("rustcraft"), None).unwrap();
    install(loaded);
    let mods = Mods::start(Some(&content), Default::default());
    let mut world_map = ServerWorldMap {
        chunks: ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::new(8, 8, 8)),
        ..Default::default()
    };
    let player = Player::new(
        1,
        "steve".into(),
        Vec3::new(1.5, 2.2, 3.5),
        Default::default(),
    );
    world_map.players.insert(1, player);
    (tmp, mods, world_map)
}

fn block_at(world_map: &ServerWorldMap, pos: IVec3) -> Option<BlockId> {
    world_map.chunks.get_block(pos).map(|block| block.id)
}

#[test]
fn a_click_on_a_scripted_block_of_an_absent_pack_does_nothing() {
    let (_tmp, _, mut world_map) = probe_and_world();
    let mut mods = Mods::start(None, Default::default());
    let seal = BlockId::from_name("probe_seal").unwrap();
    let pos = IVec3::new(2, 2, 2);
    world_map
        .chunks
        .set_block(pos, BlockData::new(seal, BlockDirection::Front));

    mods.use_block(1, UsedBlock { pos, slot: 0 }, &mut world_map);

    assert_eq!(block_at(&world_map, pos), Some(seal));
}

#[test]
fn a_registered_block_gets_its_random_ticks_in_one_call() {
    let (_tmp, mut mods, mut world_map) = probe_and_world();
    let (a, b) = (IVec3::new(1, 1, 1), IVec3::new(5, 1, 5));
    for pos in [a, b] {
        world_map
            .chunks
            .set_block(pos, BlockData::new(BlockId::Torch, BlockDirection::Front));
    }
    assert!(mods.ticks_block(BlockId::Torch));
    assert!(!mods.ticks_block(BlockId::Stone));

    mods.random_ticks(&[(a, BlockId::Torch), (b, BlockId::Torch)], &mut world_map);

    let probe_block = BlockId::from_name("probe_block").unwrap();
    assert_eq!(block_at(&world_map, a), Some(probe_block));
    assert_eq!(block_at(&world_map, b), Some(probe_block));
    assert_eq!(
        mods.run_command("probe ticks", 1, &mut world_map)
            .as_deref(),
        Some("1 2"),
        "one call, two ticks"
    );
}

#[test]
fn the_timer_runs_every_twenty_ticks() {
    let (_tmp, mut mods, mut world_map) = probe_and_world();

    for now in 1..=99 {
        mods.tick(now, &mut world_map);
    }

    assert_eq!(
        mods.run_command("probe timer", 1, &mut world_map)
            .as_deref(),
        Some("4"),
        "at 20, 40, 60 and 80"
    );
}
