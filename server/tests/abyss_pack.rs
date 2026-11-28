//! The Abyss pack (`data/content/abyss`) on a new world of seed 7: its gameplay finds the shaft
//! for `/locate abyss`, through a real server, and its worldgen carves it into the chunks there,
//! through the generator the server makes. Its seals open with keys, its Drizzle puts the torches
//! out, its strata show their titles, and its glass moths fly to the lamps and dim them. Each
//! test copies the content files of the game and of the pack, with the pack's built `.wasm`,
//! into a temporary assets folder, and installs the same content, so that they can share their
//! process. The game has no command that moves a player, so a test puts its player where it
//! wants it by writing its file in the world before it joins (`put_player`). The `.wasm` are
//! built by `just build-mods`, which `just test` and `just check` run first.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use bevy::math::{IVec3, Vec3};
use bevy::transform::components::Transform;
use bevy_renet::netcode::{ClientAuthentication, NetcodeClientTransport};
use bevy_renet::RenetClient;
use server::mods::{ModLimits, Mods};
use server::{ServerWorldMap, WorldGenerator};
use shared::content::{content, install, Content};
use shared::messages::{
    AuthRegisterRequest, ChatMessageRequest, ClientToServerMessage, NetworkAction,
    PlayerFrameInput, ServerToClientMessage,
};
use shared::players::game_mode::GameMode;
use shared::players::Player;
use shared::world::{
    raycast, BlockData, BlockDirection, BlockId, ChunkMap, FaceDirectionExt, ItemId, MobIntent,
};
use shared::{
    game_message_to_payload, get_shared_renet_config, payload_to_game_message,
    ChannelResolvableExt, ContentSource, GameFolderPaths, GameServerConfig, ModSource,
    NewWorldSettings, PROTOCOL_ID, STC_AUTH_CHANNEL, STC_CHUNK_DATA_CHANNEL, STC_STANDARD_CHANNEL,
};

const SEED: u32 = 7;
const WAIT_TIMEOUT: Duration = Duration::from_secs(20);
/// The id the server gives the client of the tests, and so the stem of its player's file.
const CLIENT_ID: u64 = 7;
/// The name of the world of the tests.
const WORLD: &str = "abyss";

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
    /// The chunks the server sent, kept up to date by its updates.
    world: ChunkMap,
    /// The time of the last input sent.
    time_ms: u64,
}

impl TestClient {
    /// Connects, then joins as `username`.
    fn join(server_addr: std::net::SocketAddr, username: &str) -> Self {
        let authentication = ClientAuthentication::Unsecure {
            server_addr,
            client_id: CLIENT_ID,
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
                    let message: ServerToClientMessage = payload_to_game_message(&payload).unwrap();
                    self.apply_to_world(&message);
                    self.inbox.push(message);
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

    /// The next chat message of the server: the answers to the commands, the lines of the
    /// mods and the notices.
    fn wait_for_chat(&mut self) -> String {
        self.wait_for("a chat message of the server", |m| match m {
            ServerToClientMessage::ChatMessage(message) if message.author == "Server" => {
                Some(message.content.clone())
            }
            _ => None,
        })
    }

    /// Sends `line`, and returns the answer of the server.
    fn ask(&mut self, line: &str) -> String {
        self.send(ClientToServerMessage::ChatMessage(ChatMessageRequest {
            content: line.to_string(),
        }));
        self.wait_for_chat()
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

    /// Pumps for `time`, and returns the titles that arrived meanwhile.
    fn titles_for(&mut self, time: Duration) -> Vec<(String, String)> {
        let start = Instant::now();
        let mut titles = Vec::new();
        while start.elapsed() < time {
            self.pump();
            self.inbox.retain(|m| match m {
                ServerToClientMessage::ModTitle { title, subtitle } => {
                    titles.push((title.clone(), subtitle.clone()));
                    false
                }
                _ => true,
            });
        }
        titles
    }

    /// A right click with the camera `camera`, slot 0 selected, then its release. Returns the
    /// time of the click.
    fn right_click(&mut self, camera: Transform) -> u64 {
        let click = self.input(PlayerFrameInput {
            delta_ms: 16,
            inputs: [NetworkAction::RightClick].into(),
            camera,
            hotbar_slot: 0,
            ..Default::default()
        });
        self.input(PlayerFrameInput {
            delta_ms: 16,
            camera,
            ..Default::default()
        });
        click
    }

    /// Sends `input`, and returns its time.
    fn input(&mut self, input: PlayerFrameInput) -> u64 {
        self.time_ms += 1;
        let time_ms = self.time_ms;
        self.send(ClientToServerMessage::PlayerInputs(vec![
            PlayerFrameInput { time_ms, ..input },
        ]));
        time_ms
    }

    /// How many `item` the inventory holds, as the server tells the player once it applied its
    /// input of `time_ms`.
    fn count_after(&mut self, item: ItemId, time_ms: u64) -> u32 {
        self.wait_for("the inventory", |m| match m {
            ServerToClientMessage::PlayerUpdate(update) if update.last_ack_time >= time_ms => {
                let inventory = update.inventory.as_ref()?;
                Some(
                    inventory
                        .inner
                        .values()
                        .filter(|stack| stack.item_id == item)
                        .map(|stack| stack.nb)
                        .sum(),
                )
            }
            _ => None,
        })
    }

    /// The glass moths sent since the last call, as their positions and what they were told.
    fn take_moths(&mut self) -> Vec<(Vec3, MobIntent)> {
        let mut moths = Vec::new();
        self.inbox.retain(|m| match m {
            ServerToClientMessage::MobUpdate(update)
                if content().mob_names[update.mob.kind.index()] == "glass_moth" =>
            {
                moths.push((update.mob.position, update.mob.intent));
                false
            }
            _ => true,
        });
        moths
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

/// Starts a solo server of a new world of `SEED` in `paths`, which watches its content files and
/// runs its packs' mods.
fn start_server(paths: &GameFolderPaths) -> (std::net::SocketAddr, thread::JoinHandle<()>) {
    let socket =
        server::acquire_local_ephemeral_udp_socket(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
    let addr = socket.local_addr().unwrap();
    let config = GameServerConfig {
        world_name: WORLD.to_string(),
        is_solo: true,
        saves: None,
        max_render_distance: 2,
        max_players: shared::MAX_PLAYERS,
        new_world: NewWorldSettings {
            seed: Some(SEED),
            ..Default::default()
        },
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

/// Puts the player of the tests at `at` for its next join, flying in creative with nothing in
/// its inventory: its file in the world says so. The game has no command that moves a player.
fn put_player(paths: &GameFolderPaths, at: Vec3) {
    let mut player = Player::new(CLIENT_ID, "delver".into(), at, Transform::default());
    player.game_mode = GameMode::Creative;
    player.is_flying = true;
    player.on_ground = false;
    let players = paths
        .game_folder_path
        .join("saves")
        .join(WORLD)
        .join("players");
    std::fs::create_dir_all(&players).unwrap();
    std::fs::write(
        players.join(format!("{CLIENT_ID}.ron")),
        ron::ser::to_string(&player).unwrap(),
    )
    .unwrap();
}

/// Starts the server of `paths` with the player of the tests at `at`, and joins it.
fn join_at(paths: &GameFolderPaths, at: Vec3) -> (TestClient, thread::JoinHandle<()>) {
    put_player(paths, at);
    let (addr, server) = start_server(paths);
    (TestClient::join(addr, "delver"), server)
}

/// The centre of the column of the shaft whose mouth is at `top`, `depth` blocks below `top`.
fn in_shaft(top: IVec3, depth: i32) -> Vec3 {
    Vec3::new(
        top.x as f32 + 0.5,
        (top.y - depth) as f32,
        top.z as f32 + 0.5,
    )
}

/// A camera at `eye` looking straight up, or straight down.
fn camera(eye: Vec3, up: bool) -> Transform {
    let towards = if up { Vec3::Y } else { Vec3::NEG_Y };
    Transform::from_translation(eye).looking_at(eye + towards, Vec3::Z)
}

/// The cells of the seal `depth` blocks below the mouth at `top`: a disc of radius 6.
fn disc(top: IVec3, depth: i32) -> Vec<IVec3> {
    let mut cells = Vec::new();
    for dx in -6..=6 {
        for dz in -6..=6 {
            if dx * dx + dz * dz < 36 {
                cells.push(IVec3::new(top.x + dx, top.y - depth, top.z + dz));
            }
        }
    }
    cells
}

fn block_of(world: &ChunkMap, at: IVec3) -> Option<BlockId> {
    world.get_block(at).map(|block| block.id)
}

/// Replaces the `gameplay.wasm` of the Abyss in `paths` with itself, as `build-mods.sh` puts a
/// new one: written aside, then renamed. The server reloads a mod whose bytes changed only, so a
/// custom section, which changes nothing the component does, is added to it each time.
fn reload_gameplay(paths: &GameFolderPaths) {
    let pack = paths.assets_folder_path.join("content").join("abyss");
    let mut bytes = std::fs::read(pack.join("gameplay.wasm")).unwrap();
    // id 0, the size of what follows, then the name `reload` and nothing
    bytes.extend_from_slice(&[0, 7, 6]);
    bytes.extend_from_slice(b"reload");
    std::fs::write(pack.join("gameplay.wasm.tmp"), bytes).unwrap();
    std::fs::rename(pack.join("gameplay.wasm.tmp"), pack.join("gameplay.wasm")).unwrap();
}

/// Waits for the chat line that tells the Abyss's mod was reloaded.
fn wait_for_reload(client: &mut TestClient) {
    loop {
        let line = client.wait_for_chat();
        assert!(!line.starts_with("Mod abyss not"), "{line}");
        if line == "Mod abyss reloaded" {
            return;
        }
    }
}

#[test]
fn the_mouth_opens_with_one_key_and_not_with_an_empty_hand() {
    let (_tmp, paths) = game_folder();
    let top = locate_abyss(&paths);
    let (mut client, server) = join_at(&paths, in_shaft(top, 4));
    let seal = named("abyss_seal");
    let mouth = disc(top, 1);
    client.wait_for_world("the mouth's seal", |world| {
        mouth.iter().all(|&at| block_of(world, at) == Some(seal))
    });
    let up = camera(in_shaft(top, 3), true);

    client.right_click(up);

    assert_eq!(client.wait_for_chat(), "The seal wants 1 more key(s)");
    assert_eq!(
        client.ask("/abyss").split(';').next(),
        Some("mouth: closed, 0/1 keys, second seal: closed, 0/3 keys")
    );
    assert!(mouth
        .iter()
        .all(|&at| block_of(&client.world, at) == Some(seal)));

    let key = ItemId::from_name("abyss_key").expect("the pack's key");
    client.ask("/give abyss_key 1");
    let click = client.right_click(up);

    client.wait_for_world("the mouth opened", |world| {
        mouth.iter().all(|&at| block_of(world, at).is_none())
    });
    let wall = IVec3::new(top.x + 6, top.y - 1, top.z);
    assert!(block_of(&client.world, wall).is_some(), "the wall stays");
    assert_eq!(
        block_of(&client.world, IVec3::new(top.x, top.y - 26, top.z)),
        Some(seal),
        "the second seal stays"
    );
    assert_eq!(client.count_after(key, click), 0, "the key was taken");
    let (name, volume) = client.wait_for("the sound", |m| match m {
        ServerToClientMessage::ModSound { name, volume, .. } => Some((name.clone(), *volume)),
        _ => None,
    });
    assert_eq!((name.as_str(), volume), ("abyss/seal_open", 1.0));
    client.wait_for("the title of the seal", |m| match m {
        ServerToClientMessage::ModTitle { title, .. } if title == "The seal gives way" => Some(()),
        _ => None,
    });
    client.exit(server);
}

#[test]
fn the_second_seal_counts_three_keys_across_a_reload() {
    let (_tmp, paths) = game_folder();
    let top = locate_abyss(&paths);
    let (mut client, server) = join_at(&paths, in_shaft(top, 24));
    let seal = named("abyss_seal");
    let second = disc(top, 26);
    client.wait_for_world("the second seal", |world| {
        second.iter().all(|&at| block_of(world, at) == Some(seal))
    });
    let down = camera(in_shaft(top, 23), false);
    client.ask("/give abyss_key 3");

    client.right_click(down);
    assert_eq!(client.wait_for_chat(), "The seal wants 2 more key(s)");
    client.right_click(down);
    assert_eq!(client.wait_for_chat(), "The seal wants 1 more key(s)");
    reload_gameplay(&paths);
    wait_for_reload(&mut client);
    client.right_click(down);

    client.wait_for_world("the second seal opened", |world| {
        second.iter().all(|&at| block_of(world, at).is_none())
    });
    assert_eq!(
        client.ask("/abyss").split(';').next(),
        Some("mouth: closed, 0/1 keys, second seal: open")
    );
    client.exit(server);
}

#[test]
fn entering_a_stratum_shows_its_title_once() {
    let (_tmp, paths) = game_folder();
    let top = locate_abyss(&paths);
    let drizzle = (
        "The Drizzle".to_string(),
        "Torches do not last here".to_string(),
    );
    let glass = (
        "The Glass".to_string(),
        "Something loves the light".to_string(),
    );
    let shown = Duration::from_secs(3);

    let (mut client, server) = join_at(&paths, in_shaft(top, 10));
    assert_eq!(client.titles_for(shown), [drizzle]);
    client.exit(server);

    let (mut client, server) = join_at(&paths, in_shaft(top, 34));
    assert_eq!(client.titles_for(shown), [glass]);
    client.exit(server);

    let (mut client, server) = join_at(&paths, in_shaft(top, 12));
    assert_eq!(
        client.titles_for(shown),
        [],
        "the Drizzle was shown already"
    );
    client.exit(server);
}

#[test]
fn a_moth_flies_to_the_nearest_lamp_dims_it_and_remembers_across_a_reload() {
    let (_tmp, paths) = game_folder();
    let top = locate_abyss(&paths);
    let (lamp, dim) = (named("abyss_lamp"), named("abyss_lamp_dim"));

    // a lamp put on the ground over the shaft, far above its nests
    let over = in_shaft(top, -3);
    let (mut client, server) = join_at(&paths, over);
    client.ask("/give abyss_lamp 1");
    let down = camera(over + Vec3::Y * 0.5, false);
    let start = Instant::now();
    let ground = loop {
        if let Some(hit) = raycast::raycast(&client.world, &down, &over, Default::default()) {
            break hit;
        }
        assert!(start.elapsed() < WAIT_TIMEOUT, "the ground never arrived");
        client.pump();
    };
    let at = ground.position + ground.face.to_ivec3();
    client.right_click(down);
    client.wait_for_world("the lamp", |world| block_of(world, at) == Some(lamp));
    client.exit(server);

    // a moth 8 blocks over it
    let centre = at.as_vec3() + Vec3::splat(0.5);
    let (mut client, server) = join_at(&paths, centre + Vec3::new(0.0, 7.5, 0.0));
    assert_eq!(client.ask("/abyss moth"), "A glass moth appears");
    let start = Instant::now();
    let target = loop {
        let told = client
            .take_moths()
            .into_iter()
            .find_map(|(_, intent)| match intent {
                MobIntent::FlyTo(to) => Some(to),
                _ => None,
            });
        if let Some(to) = told {
            break to;
        }
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "the moth was never told to fly"
        );
        client.pump();
    };
    assert!(
        target.distance(centre) < 0.01,
        "to {target}, not the lamp {centre}"
    );

    reload_gameplay(&paths);
    wait_for_reload(&mut client);
    let mut nearest = f32::MAX;
    while nearest > 1.5 {
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "the moth came no nearer than {nearest} to {centre}"
        );
        client.pump();
        for (position, intent) in client.take_moths() {
            nearest = nearest.min(position.distance(centre));
            assert!(
                matches!(intent, MobIntent::FlyTo(to) if to == target)
                    || intent == MobIntent::Stand,
                "the moth was told {intent:?}"
            );
        }
    }
    let settled = Instant::now();

    client.wait_for_world("the lamp dimmed", |world| block_of(world, at) == Some(dim));
    assert!(
        settled.elapsed() >= Duration::from_secs(9),
        "dimmed {:?} after settling",
        settled.elapsed()
    );
    assert!(client.ask("/abyss").ends_with("moths: 1, dimmed: 1"));
    reload_gameplay(&paths);
    wait_for_reload(&mut client);
    let told = client.ask("/abyss");
    assert!(told.ends_with("moths: 1, dimmed: 1"), "{told}");
    client.exit(server);
}

/// The content of the game and of the Abyss installed, as the servers of the other tests install
/// it, the Abyss's mod loaded on it (on the ground of seed 0, as no server set its seed), and a
/// world whose chunks around the blocks `min..=max` are loaded and empty.
fn abyss_and_world(paths: &GameFolderPaths, min: IVec3, max: IVec3) -> (Mods, ServerWorldMap) {
    let content = paths.assets_folder_path.join("content");
    let (loaded, ..) = Content::load_packs(&content.join("rustcraft"), None).unwrap();
    install(loaded);
    let mods = Mods::start(Some(&content), ModLimits::default());
    let world_map = ServerWorldMap {
        chunks: ChunkMap::with_loaded_region(min, max),
        ..Default::default()
    };
    (mods, world_map)
}

#[test]
fn a_torch_goes_out_in_the_drizzle_and_not_above() {
    let (_tmp, paths) = game_folder();
    let (mut mods, mut world_map) = abyss_and_world(&paths, IVec3::ZERO, IVec3::ZERO);
    let top = mods
        .locate("abyss", IVec3::ZERO, &mut world_map)
        .flatten()
        .expect("the shaft");
    world_map.chunks =
        ChunkMap::with_loaded_region(top - IVec3::new(8, 30, 8), top + IVec3::new(8, 4, 8));
    let wall_torch = named("wall_torch");
    let (in_drizzle, on_wall, above) = (
        top - IVec3::new(0, 10, 0),
        top + IVec3::new(5, -20, 0),
        top + IVec3::new(0, 2, 0),
    );
    for (at, id) in [
        (in_drizzle, BlockId::Torch),
        (on_wall, wall_torch),
        (above, BlockId::Torch),
    ] {
        world_map
            .chunks
            .set_block(at, BlockData::new(id, BlockDirection::Front));
    }

    mods.random_ticks(
        &[
            (in_drizzle, BlockId::Torch),
            (on_wall, wall_torch),
            (above, BlockId::Torch),
        ],
        &mut world_map,
    );

    assert_eq!(block_of(&world_map.chunks, in_drizzle), None);
    assert_eq!(block_of(&world_map.chunks, on_wall), None);
    assert_eq!(block_of(&world_map.chunks, above), Some(BlockId::Torch));
    let sticks: Vec<Vec3> = world_map
        .dropped_items
        .to_saved()
        .into_iter()
        .filter(|item| item.stack.item_id == ItemId::Stick)
        .map(|item| item.position)
        .collect();
    assert_eq!(sticks.len(), 2, "{sticks:?}");
    assert!(sticks
        .iter()
        .any(|at| at.distance(in_drizzle.as_vec3()) < 1.5));
    assert!(mods.take_notices().is_empty());
}

#[test]
fn a_nest_keeps_three_moths_near() {
    let (_tmp, paths) = game_folder();
    let (mut mods, mut world_map) = abyss_and_world(&paths, IVec3::splat(-16), IVec3::splat(31));
    let nest_block = named("abyss_moth_nest");
    let nest = IVec3::new(4, 4, 4);
    world_map
        .chunks
        .set_block(nest, BlockData::new(nest_block, BlockDirection::Front));

    for _ in 0..5 {
        mods.random_ticks(&[(nest, nest_block)], &mut world_map);
    }

    let moths: Vec<Vec3> = world_map
        .mobs
        .values()
        .filter(|mob| content().mob_names[mob.kind.index()] == "glass_moth")
        .map(|mob| mob.position)
        .collect();
    assert_eq!(moths.len(), 3, "{moths:?}");
    assert_eq!(world_map.mobs.len(), 3);
    assert!(moths.iter().all(|at| at.distance(nest.as_vec3()) <= 24.0));
    assert!(mods.take_notices().is_empty());
}
