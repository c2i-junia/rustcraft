//! The hooks of the mods: the right clicks on a `Scripted` block, the random ticks of a block, a
//! timer and a place of `/locate`, through the probe pack (`fixtures/packs/probe`). Its mod takes
//! a stone from a player who clicks `probe_seal` holding one and removes the seal, turns the
//! torches its random ticks land on into `probe_block`, counts its timer every 20 ticks and finds
//! the place `probe` at (123, 64, -45), and `/probe show` shows a title and plays a sound. Every test installs the same content (the game's and
//! `probe.ron`), so that they can share their process.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use bevy::math::{IVec3, Vec3};
use bevy::transform::components::Transform;
use bevy_renet::netcode::{ClientAuthentication, NetcodeClientTransport};
use bevy_renet::RenetClient;
use server::hub::RealmLink;
use server::mods::{
    is_time_warning, reserved_of, testing, ModEvent, Mods, NetworkHandle, NetworkInstance,
};
use server::PendingTransfers;
use server::{ServerWorldMap, WorldGenerator};
use shared::content::{install, Content};
use shared::messages::{
    AuthRegisterRequest, BossBarColour, CameraSubjectView, ChatMessageRequest,
    ClientToServerMessage, FilmStyle, GhostFrame, GhostStyle, InteractMark, LangText,
    ModBossBarView, NetworkAction, PlayerFrameInput, RoundHudView, RoundIntroView,
    RoundResultsView, RoundVerdict, SceneryChange, ServerToClientMessage, WaitingRoomView,
};
use shared::players::blocks::{UsedBlock, UsedItem};
use shared::players::game_mode::{DamageSource, DeathCause, GameMode};
use shared::players::Player;
use shared::world::depths::Underground;
use shared::world::{
    lair, raycast, Biomes, BlockData, BlockDirection, BlockId, ChunkMap, FaceDirectionExt, ItemId,
    RaycastResponse, TerrainNoises, Veil, WorldGenSettings, WorldRules,
};
use shared::{
    game_message_to_payload, get_shared_renet_config, payload_to_game_message,
    ChannelResolvableExt, ContentSource, GameFolderPaths, GameServerConfig, ModSource,
    NewWorldSettings, PROTOCOL_HASH,
};

/// What a wait gives up after: a hang, never a loaded machine, is that slow
/// (`docs/how-to/run-the-tests.md`, "A loaded machine").
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);

struct TestClient {
    client: RenetClient,
    transport: NetcodeClientTransport,
    inbox: Vec<ServerToClientMessage>,
    players: server::testing::PlayerViews,
    last_pump: Instant,
    /// The chunks the server sent, kept up to date by its updates.
    world: ChunkMap,
    /// The time of the last input sent.
    time_ms: u64,
}

impl TestClient {
    /// Connects, then joins as `username`, once sent the content.
    fn join(server_addr: std::net::SocketAddr, username: &str) -> Self {
        Self::join_as(server_addr, username, 7)
    }

    /// `join`, as the client and the player `client_id`.
    fn join_as(server_addr: std::net::SocketAddr, username: &str, client_id: u64) -> Self {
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
        let mut client = Self {
            client: RenetClient::new(get_shared_renet_config()),
            transport: NetcodeClientTransport::new(now, authentication, socket).unwrap(),
            inbox: Vec::new(),
            players: server::testing::PlayerViews::new(client_id),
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
                chunk_cache: false,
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
            for channel in server::testing::STC_READ_ORDER {
                while let Some(payload) = self.client.receive_message(channel) {
                    let message: ServerToClientMessage = payload_to_game_message(&payload).unwrap();
                    self.apply_to_world(&message);
                    self.players.read(&message);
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
                for update in &updates.updates {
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

    /// Lets the player fall to the ground, and returns where it stands. The server holds a player
    /// still while the chunks under it are not there yet (`is_terrain_loaded`), which a loaded
    /// machine generates late: the inputs go again until the player stands.
    fn land(&mut self, what: &str) -> Vec3 {
        let start = Instant::now();
        loop {
            let landed = self.input((0..40).map(|_| PlayerFrameInput {
                delta_ms: 100,
                ..Default::default()
            }));
            let movement = self.wait_for_player(what, |m| match m {
                update if update.last_ack_time == landed => Some(update.movement),
                _ => None,
            });
            if movement.on_ground {
                return movement.position;
            }
            assert!(start.elapsed() < WAIT_TIMEOUT, "never {what}");
        }
    }

    /// How many stones the inventory holds, as the server tells the player once it applied its
    /// input of `time_ms`.
    fn stones_after(&mut self, time_ms: u64) -> u32 {
        self.wait_for_player("the inventory", |m| match m {
            update if update.last_ack_time >= time_ms => {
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
        let position = self.land("the player on the ground");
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
    server::testing::generation_at_full_priority();
    let config = GameServerConfig {
        world_name: "hooked".to_string(),
        is_solo: true,
        solo_host: None,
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

/// The probe's worldgen declares a vault and a body: the answer to a join carries them, for the
/// client to weigh and pull its player as the server does.
#[test]
fn the_join_answer_carries_the_vault_and_the_declared_bodies() {
    let (_tmp, paths) = game_folder_with_worldgen();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");

    let (vault, bodies) = client.wait_for("the answer to the join", |m| match m {
        ServerToClientMessage::AuthRegisterResponse(answer) => {
            Some((answer.vault, answer.bodies.clone()))
        }
        _ => None,
    });

    let vault = vault.expect("the probe's vault");
    assert!(vault.void_bottom > vault.fade_bottom);
    assert_eq!(bodies.len(), 1);
    assert_eq!(bodies[0].look, shared::world::BlockId::Stone);
    client.exit(server);
}

/// The probe's worldgen lays a veil from -90 up to -60 in its well, whose surface is at -100:
/// the answer to a join carries it with the well, for the clients to draw.
#[test]
fn the_join_answer_carries_the_veil() {
    let (_tmp, paths) = game_folder_with_worldgen();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");

    let wells = client.wait_for("the answer to the join", |m| match m {
        ServerToClientMessage::AuthRegisterResponse(answer) => Some(answer.sky_wells.clone()),
        _ => None,
    });

    assert_eq!(wells.len(), 1);
    assert_eq!(
        wells[0].veil,
        Some(Veil {
            top: -60,
            bottom: -90,
            flock: 3
        })
    );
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
    let position = client.land("the player on the ground");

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
fn the_side_panel_is_sent_cut_and_only_when_it_changed_and_the_action_bar_each_time() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    let sidebars = |client: &mut TestClient| -> Vec<(String, Vec<String>)> {
        let mut sent = Vec::new();
        client.inbox.retain(|m| match m {
            ServerToClientMessage::ModSidebar { title, lines } => {
                sent.push((title.clone(), lines.clone()));
                false
            }
            _ => true,
        });
        sent
    };
    let action_bar = |client: &mut TestClient| {
        client.wait_for("the action bar", |m| match m {
            ServerToClientMessage::ModActionBar { text } => Some(text.clone()),
            _ => None,
        })
    };

    // twice the same panel, then a line over the hotbar: the panel was sent once, before it
    for _ in 0..2 {
        assert_eq!(client.ask("/probe sidebar Probe 20"), "ok");
    }
    assert_eq!(client.ask("/probe actionbar time 0:42"), "ok");
    assert_eq!(action_bar(&mut client), "time 0:42");
    let sent = sidebars(&mut client);
    assert_eq!(sent.len(), 1, "the same panel is not sent again");
    let (title, lines) = &sent[0];
    assert_eq!(title, "Probe");
    assert_eq!(lines.len(), 15, "cut to 15 lines");
    assert_eq!(lines[0], "line 1");
    assert_eq!(lines[14], "line 15");

    // another panel, whose last line is cut to 40 characters; then taken away, once
    assert_eq!(client.ask("/probe sidebar Other 3"), "ok");
    for _ in 0..2 {
        assert_eq!(client.ask("/probe sidebar - 0"), "ok");
    }
    assert_eq!(client.ask("/probe actionbar"), "ok");
    assert_eq!(
        action_bar(&mut client),
        "",
        "an empty line takes the bar away"
    );
    let sent = sidebars(&mut client);
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert_eq!(sent[0].1, ["line 1", "line 2", &"y".repeat(40)]);
    assert!(sent[1].1.is_empty(), "taken away");
    client.exit(server);
}

#[test]
fn the_boss_bar_of_a_mod_is_sent_only_when_it_changed_and_a_map_it_lacks_is_refused() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    let bars = |client: &mut TestClient| -> Vec<Option<ModBossBarView>> {
        let mut sent = Vec::new();
        client.inbox.retain(|m| match m {
            ServerToClientMessage::ModBossBar(bar) => {
                sent.push(bar.clone());
                false
            }
            _ => true,
        });
        sent
    };
    // twice the same bar, then a lower one past its 0 to 1, then taken away twice; a line over
    // the hotbar after them tells they were all sent
    for _ in 0..2 {
        assert_eq!(client.ask("/probe bossbar 0.5 givre"), "ok");
    }
    assert_eq!(client.ask("/probe bossbar -3 braise"), "ok");
    for _ in 0..2 {
        assert_eq!(client.ask("/probe bossbar -"), "ok");
    }
    assert_eq!(client.ask("/probe actionbar done"), "ok");
    client.wait_for("the action bar", |m| match m {
        ServerToClientMessage::ModActionBar { text } => Some(text.clone()),
        _ => None,
    });
    let sent = bars(&mut client);
    assert_eq!(sent.len(), 3, "{sent:?}");
    let first = sent[0].as_ref().unwrap();
    assert_eq!(first.title.key, "probe.boss");
    assert_eq!(first.title.args, ["0.5"]);
    assert_eq!(
        (first.fraction, first.colour, first.music),
        (0.5, BossBarColour::Givre, true)
    );
    let second = sent[1].as_ref().unwrap();
    assert_eq!(
        (second.fraction, second.colour),
        (0.0, BossBarColour::Braise)
    );
    assert_eq!(sent[2], None, "taken away once");

    // the pack has no maps, and a name of a map is plain
    let answer = client.ask("/probe map-place room 0 64 0");
    assert!(answer.contains("cannot read maps/room.ron"), "{answer}");
    let answer = client.ask("/probe map-place ../room 0 64 0");
    assert!(answer.contains("is no name of a map"), "{answer}");
    client.exit(server);
}

/// The changes of the scenery a client was sent since the last call, in order.
fn scenery_changes(client: &mut TestClient) -> Vec<SceneryChange> {
    let mut sent = Vec::new();
    client.inbox.retain(|m| match m {
        ServerToClientMessage::Scenery(changes) => {
            sent.extend(changes.iter().cloned());
            false
        }
        _ => true,
    });
    sent
}

/// Pumps `client` until a round trip went by: what the server sent before it has come.
fn round_trip(client: &mut TestClient) {
    assert!(!client.ask("/list").is_empty());
}

#[test]
fn the_scenery_of_a_mod_reaches_every_player_those_who_join_later_too_and_goes_with_it() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    // a label twice, a film past its bounds and a marked block: sent once each
    for _ in 0..2 {
        assert_eq!(
            client.ask("/probe label title 0 80 0 probe.title probe.sub"),
            "ok"
        );
    }
    assert_eq!(client.ask("/probe film gate 10 64 4 0 300 4.2 frost"), "ok");
    assert_eq!(client.ask("/probe mark-block 3 64 -2 probe.use"), "ok");
    round_trip(&mut client);
    let sent = scenery_changes(&mut client);
    assert_eq!(sent.len(), 3, "{sent:?}");
    let SceneryChange::Label {
        id,
        label: Some(label),
    } = &sent[0]
    else {
        panic!("{sent:?}");
    };
    assert_eq!(id, "probe/title", "named after its pack");
    assert_eq!(label.text.key, "probe.title");
    assert_eq!(label.subtitle.as_ref().unwrap().args, ["2", "8"]);
    assert_eq!(
        (label.size, label.max_distance, label.color),
        (3.0, 96.0, 0xFFC14D)
    );
    let SceneryChange::Film {
        film: Some(film), ..
    } = &sent[1]
    else {
        panic!("{sent:?}");
    };
    assert_eq!(film.min, Vec3::new(0.0, 64.0, 4.0), "its corners in order");
    assert_eq!(
        film.max,
        Vec3::new(10.0, 128.0, 4.2),
        "its sides within 64 blocks"
    );
    assert_eq!(film.style, FilmStyle::Frost);
    assert_eq!(
        sent[2],
        SceneryChange::BlockMark {
            pos: IVec3::new(3, 64, -2),
            mark: Some(InteractMark {
                prompt: LangText {
                    key: "probe.use".into(),
                    args: vec![]
                },
                color: 0xFF6A1A
            })
        }
    );

    // a player who joins later is sent all of it at once
    let mut late = TestClient::join_as(addr, "late", 8);
    round_trip(&mut late);
    let mut joined = scenery_changes(&mut late);
    joined.sort_by_key(|change| format!("{change:?}"));
    let mut expected = sent.clone();
    expected.sort_by_key(|change| format!("{change:?}"));
    assert_eq!(joined, expected);

    // a label taken away, a marked mob gone: both players are told
    assert_eq!(client.ask("/probe label title -"), "ok");
    let mob = client.ask("/probe mark-spawn");
    let (hi, lo) = mob.split_once(' ').expect("the id of the mob");
    let id =
        (u128::from(hi.parse::<u64>().unwrap()) << 64) | u128::from(lo.parse::<u64>().unwrap());
    assert_eq!(client.ask(&format!("/probe remove-mob {hi} {lo}")), "ok");
    round_trip(&mut client);
    round_trip(&mut late);
    let label_gone = SceneryChange::Label {
        id: "probe/title".into(),
        label: None,
    };
    for client in [&mut client, &mut late] {
        let sent = scenery_changes(client);
        assert_eq!(sent.len(), 3, "{sent:?}");
        assert_eq!(sent[0], label_gone);
        assert!(matches!(&sent[1], SceneryChange::MobMark { mob, mark: Some(_) } if *mob == id));
        assert_eq!(
            sent[2],
            SceneryChange::MobMark {
                mob: id,
                mark: None
            }
        );
    }

    // the mod stops: what it set goes
    client.send(ClientToServerMessage::ChatMessage(ChatMessageRequest {
        content: "/probe panic".to_string(),
    }));
    let notice = client.wait_for_chat();
    assert!(notice.starts_with("Mod probe disabled: "), "{notice}");
    round_trip(&mut late);
    let mut gone = scenery_changes(&mut late);
    gone.sort_by_key(|change| format!("{change:?}"));
    assert_eq!(
        gone,
        vec![
            SceneryChange::BlockMark {
                pos: IVec3::new(3, 64, -2),
                mark: None
            },
            SceneryChange::Film {
                id: "probe/gate".into(),
                film: None
            },
        ]
    );
    drop(late);
    client.exit(server);
}

#[test]
fn the_players_a_spectator_may_follow_are_sent_cut_and_only_when_they_changed() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    // twice the same players, then 20 of them, then its eyes back twice; a line over the
    // hotbar after them tells they were all sent
    for _ in 0..2 {
        assert_eq!(client.ask("/probe spectate 7 8"), "ok");
    }
    let many: Vec<String> = (1..=20).map(|id| id.to_string()).collect();
    assert_eq!(
        client.ask(&format!("/probe spectate {}", many.join(" "))),
        "ok"
    );
    for _ in 0..2 {
        assert_eq!(client.ask("/probe spectate -"), "ok");
    }
    assert_eq!(client.ask("/probe actionbar done"), "ok");
    client.wait_for("the action bar", |m| match m {
        ServerToClientMessage::ModActionBar { text } => Some(text.clone()),
        _ => None,
    });
    let mut sent = Vec::new();
    client.inbox.retain(|m| match m {
        ServerToClientMessage::Spectating(players) => {
            sent.push(players.clone());
            false
        }
        _ => true,
    });
    assert_eq!(sent.len(), 3, "{sent:?}");
    let first = sent[0].as_ref().unwrap();
    assert_eq!(first.iter().map(|p| p.id).collect::<Vec<_>>(), [7, 8]);
    assert_eq!(first[0].name.chars().count(), 40, "cut to 40 characters");
    assert_eq!(first[0].color, 0x5F_E1FF, "a colour is 0xRRGGBB");
    assert_eq!(sent[1].as_ref().unwrap().len(), 16, "16 players at most");
    assert_eq!(sent[2], None, "its eyes back, once");
    client.exit(server);
}

#[test]
fn the_texts_sounds_looks_slots_zones_and_cooldowns_of_a_mod_reach_its_player() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    let names = client.wait_for("the join answer", |m| match m {
        ServerToClientMessage::AuthRegisterResponse(answer) => Some(answer.mod_names.clone()),
        _ => None,
    });
    assert_eq!(
        names.used_items,
        [ItemId::Stick],
        "the client predicts nothing of a stick"
    );

    assert_eq!(client.ask("/probe sound-for ui/depth 0.5 1.5"), "ok");
    let sound = client.wait_for("the sound", |m| match m {
        ServerToClientMessage::ModSoundHere {
            name,
            volume,
            pitch,
        } => Some((name.clone(), *volume, *pitch)),
        _ => None,
    });
    assert_eq!(sound, ("ui/depth".to_string(), 0.5, 1.5));

    assert_eq!(client.ask("/probe tp-facing 0 80 0 90 -30"), "true");
    let (yaw, pitch) = client.wait_for("the look", |m| match m {
        ServerToClientMessage::ModLook { yaw, pitch } => Some((*yaw, *pitch)),
        _ => None,
    });
    assert!((yaw - 90f32.to_radians()).abs() < 1e-5 && (pitch + 30f32.to_radians()).abs() < 1e-5);

    assert_eq!(client.ask("/probe select-slot 3"), "ok");
    client.wait_for("the slot", |m| {
        matches!(m, ServerToClientMessage::SelectSlot(3)).then_some(())
    });
    assert_eq!(client.ask("/probe zones 0 0 0 1 1 1"), "ok");
    let zones = client.wait_for("the zones", |m| match m {
        ServerToClientMessage::BuildZones(zones) => Some(zones.clone()),
        _ => None,
    });
    assert_eq!(zones, Some(vec![(IVec3::ZERO, IVec3::ONE)]));
    assert_eq!(client.ask("/probe cooldown stick 40"), "ok");
    let cooldown = client.wait_for("the cooldown", |m| match m {
        ServerToClientMessage::ItemCooldown { item, ticks } => Some((*item, *ticks)),
        _ => None,
    });
    assert_eq!(cooldown, (ItemId::Stick, 40));

    // the texts of the language files, translated by the client
    assert_eq!(client.ask("/probe title-lang minigame.wins Ann"), "ok");
    let title = client.wait_for("the title", |m| match m {
        ServerToClientMessage::ModLangTitle { title, .. } => Some(title.clone()),
        _ => None,
    });
    assert_eq!(
        (title.key.as_str(), &title.args[..]),
        ("minigame.wins", &["Ann".to_string()][..])
    );
    assert_eq!(client.ask("/probe actionbar-lang minigame.go"), "ok");
    client.wait_for("the action bar", |m| match m {
        ServerToClientMessage::ModLangActionBar(text) => {
            (text.key == "minigame.go" && text.args.is_empty()).then_some(())
        }
        _ => None,
    });
    assert_eq!(client.ask("/probe tell-lang a.b 1 2"), "ok");
    client.wait_for("the line", |m| match m {
        ServerToClientMessage::ModLangChat(text) => (text.args == ["1", "2"]).then_some(()),
        _ => None,
    });
    client.exit(server);
}

#[test]
fn a_right_click_with_an_item_of_a_mod_reaches_it_through_the_simulation() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    let (_, camera) = client.seal_ahead();
    // the stones out of the way: a stick in the first slot
    assert_eq!(client.ask("/probe clear"), "ok");
    assert_eq!(client.ask("/probe set-slot 0 stick 1"), "true");

    client.right_click(camera);

    let start = Instant::now();
    loop {
        let heard = client.ask("/probe events");
        let stick = ItemId::Stick.index();
        if heard.contains(&format!("use-item 7 {stick} ")) {
            assert!(!heard.contains("none"), "the seal aimed at: {heard}");
            break;
        }
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "the click never reached the mod: {heard}"
        );
    }
    client.exit(server);
}

#[test]
fn the_waiting_room_is_sent_cut_and_only_when_it_changed() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    let rooms = |client: &mut TestClient| -> Vec<Option<WaitingRoomView>> {
        let mut sent = Vec::new();
        client.inbox.retain(|m| match m {
            ServerToClientMessage::WaitingRoom(room) => {
                sent.push(room.clone());
                false
            }
            _ => true,
        });
        sent
    };

    // twice the same room: sent once, its players cut to 32, the long name to 40 characters
    for _ in 0..2 {
        assert_eq!(client.ask("/probe waitingroom 40"), "ok");
    }
    // a room of two, then taken away twice: once
    assert_eq!(client.ask("/probe waitingroom 2"), "ok");
    for _ in 0..2 {
        assert_eq!(client.ask("/probe waitingroom -"), "ok");
    }
    // a line over the hotbar after them: once it came, they did
    assert_eq!(client.ask("/probe actionbar done"), "ok");
    client.wait_for("the action bar", |m| match m {
        ServerToClientMessage::ModActionBar { text } => Some(text.clone()),
        _ => None,
    });
    let sent = rooms(&mut client);
    assert_eq!(sent.len(), 3, "{sent:?}");
    let room = sent[0].as_ref().expect("a room");
    assert_eq!(room.title, "Probe");
    assert_eq!(room.players.len(), 32, "cut to 32 players");
    assert_eq!(room.players[1].name, "p2");
    assert!(room.players[1].ready && !room.players[0].ready);
    assert_eq!((room.ready, room.countdown), (true, Some(5)));
    let room = sent[1].as_ref().expect("a room");
    assert_eq!(room.players[1].name, "z".repeat(40), "cut to 40 characters");
    assert_eq!(sent[2], None, "taken away");
    client.exit(server);
}

#[test]
fn the_options_of_a_waiting_room_and_a_series_are_sent_cut_and_only_when_they_changed() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    // the same room twice: once, its options cut to 8 and their labels to 40 characters
    for _ in 0..2 {
        assert_eq!(client.ask("/probe waitingoptions 10"), "ok");
    }
    // a series twice, then taken away twice: once each
    for what in ["all", "all", "-", "-"] {
        assert_eq!(client.ask(&format!("/probe series {what}")), "ok");
    }
    assert_eq!(client.ask("/probe actionbar done"), "ok");
    client.wait_for("the action bar", |m| match m {
        ServerToClientMessage::ModActionBar { text } => Some(text.clone()),
        _ => None,
    });
    let (mut rooms, mut series) = (Vec::new(), Vec::new());
    client.inbox.retain(|m| match m {
        ServerToClientMessage::WaitingRoom(room) => {
            rooms.push(room.clone());
            false
        }
        ServerToClientMessage::RoundSeries(view) => {
            series.push(view.clone());
            false
        }
        _ => true,
    });
    assert_eq!(rooms.len(), 1, "{rooms:?}");
    let options = &rooms[0].as_ref().expect("a room").options;
    assert_eq!(options.len(), 8, "cut to 8 options");
    assert_eq!(options[7].id, "o7");
    assert_eq!(options[7].value, "v7");
    assert_eq!(options[0].label.chars().count(), 40);
    assert_eq!(series.len(), 2, "{series:?}");
    let view = series[0].as_ref().expect("a series");
    assert_eq!((view.best_of, view.round, view.over), (3, 2, false));
    assert_eq!(view.sides.len(), 6, "cut to 6 sides");
    assert_eq!(view.sides[0].label.chars().count(), 40);
    assert_eq!(view.sides[1].color, 0x00_FF6A, "a colour of 24 bits");
    assert!(view.sides[1].you && !view.sides[0].you);
    assert!(view.sides[2].won && !view.sides[1].won);
    assert_eq!(series[1], None, "taken away");
    client.exit(server);
}

#[test]
fn the_ceremony_of_a_round_is_sent_cut_and_only_when_it_changed() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    // twice the same: each sent once; taken away twice: once
    for what in ["all", "all", "-", "-"] {
        assert_eq!(client.ask(&format!("/probe ceremony {what}")), "ok");
    }
    assert_eq!(client.ask("/probe actionbar done"), "ok");
    client.wait_for("the action bar", |m| match m {
        ServerToClientMessage::ModActionBar { text } => Some(text.clone()),
        _ => None,
    });
    let (mut intros, mut huds, mut results) = (Vec::new(), Vec::new(), Vec::new());
    client.inbox.retain(|m| match m {
        ServerToClientMessage::RoundIntro(view) => {
            intros.push(view.clone());
            false
        }
        ServerToClientMessage::RoundHud(view) => {
            huds.push(view.clone());
            false
        }
        ServerToClientMessage::RoundResults(view) => {
            results.push(view.clone());
            false
        }
        _ => true,
    });
    assert_eq!((intros.len(), huds.len(), results.len()), (2, 2, 2));
    assert!(intros[1].is_none() && huds[1].is_none() && results[1].is_none());

    let intro: &RoundIntroView = intros[0].as_ref().unwrap();
    assert_eq!(intro.title.chars().count(), 80);
    assert_eq!(intro.goal, "probe.goal");
    assert_eq!(intro.rules.len(), 5, "cut to 5 rules");
    assert_eq!(intro.rules[0].text.chars().count(), 40);
    assert_eq!(intro.rules[0].icon, "iron_sword");
    assert_eq!(intro.countdown, Some(3));

    let hud: &RoundHudView = huds[0].as_ref().unwrap();
    assert_eq!((hud.clock.as_str(), hud.urgent), ("1:23", true));
    assert_eq!(hud.entries.len(), 6, "cut to 6 scores");
    assert_eq!(
        hud.entries[0].label.chars().count(),
        40,
        "a label may be a key of the lang files"
    );
    assert_eq!(hud.entries[0].color, 0x00_FF6A, "a colour of 24 bits");
    assert!(hud.entries[1].you && !hud.entries[0].you);
    assert_eq!(hud.objective.chars().count(), 80);

    let results: &RoundResultsView = results[0].as_ref().unwrap();
    assert_eq!(results.verdict, RoundVerdict::Victory);
    assert_eq!(results.rows.len(), 8, "cut to 8 rows");
    assert_eq!(results.rows[0].name.chars().count(), 40);
    assert_eq!(results.rows[0].score.chars().count(), 24);
    assert_eq!(
        results.rows[0].stat, "course.results.checkpoints",
        "a key of the lang files longer than a score"
    );
    assert_eq!(
        (
            results.shards,
            results.again,
            results.players,
            results.chosen,
            results.seconds
        ),
        (Some(12), 1, 2, true, 9)
    );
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

/// What the probe heard of the players and of the blocks, as `/probe events` lists it.
fn heard(mods: &mut Mods, world_map: &mut ServerWorldMap) -> String {
    mods.run_command("probe events", 1, world_map)
        .expect("the probe runs")
}

#[test]
fn the_events_of_the_players_and_of_the_blocks_reach_the_mod_in_order() {
    let (_tmp, mut mods, mut world_map) = probe_and_world();
    let other = Player::new(
        2,
        "alex".into(),
        Vec3::new(4.5, 2.2, 4.5),
        Default::default(),
    );
    world_map.players.insert(2, other);
    // what is queued once a mod asks for it, after a first look at the mods
    mods.events(&mut world_map);
    assert!(world_map.mod_events.players && world_map.mod_events.blocks);
    let stone = BlockId::Stone;
    let at = IVec3::new(1, 2, 3);
    for event in [
        ModEvent::Joined(2),
        ModEvent::BlockBroken {
            player: 2,
            pos: at,
            block: stone,
        },
        ModEvent::BlockPlaced {
            player: 2,
            pos: at,
            block: stone,
        },
    ] {
        world_map.mod_events.push(event);
    }

    mods.events(&mut world_map);

    let number = stone.index();
    assert_eq!(
        heard(&mut mods, &mut world_map),
        format!("joined 2, broken 1 2 3 {number} 2, placed 1 2 3 {number} 2")
    );
    assert!(world_map.mod_events.queue.is_empty());

    // a death is found, told once, with the player whose arrow killed
    let alex = world_map.players.get_mut(&2).unwrap();
    alex.hurt(100, DamageSource::Arrow(1));
    assert!(alex.is_dead());
    mods.events(&mut world_map);
    mods.events(&mut world_map);
    // a death a mod is told of by whoever killed: never told twice
    world_map.mod_events.push(ModEvent::Died {
        player: 2,
        killer: Some(1),
    });
    mods.events(&mut world_map);
    world_map.players.get_mut(&2).unwrap().respawn(Vec3::ZERO);
    world_map.mod_events.push(ModEvent::Respawned(2));
    // dead and back before the mods looked: the death is told first
    world_map.players.get_mut(&1).unwrap().health = 0;
    world_map.players.get_mut(&1).unwrap().respawn(Vec3::ZERO);
    world_map.mod_events.push(ModEvent::Respawned(1));
    world_map.mod_events.push(ModEvent::Left(2));
    mods.events(&mut world_map);

    assert_eq!(
        heard(&mut mods, &mut world_map),
        format!(
            "joined 2, broken 1 2 3 {number} 2, placed 1 2 3 {number} 2, died 2 by 1, \
             respawned 2, died 1 by none, respawned 1, left 2"
        )
    );
}

/// A player killed by another's blow is told with its killer: queued where the blow lands
/// (`simulation`), or found by its death cause.
#[test]
fn a_death_by_a_blow_names_the_striker() {
    let (_tmp, mut mods, mut world_map) = probe_and_world();
    for (id, name) in [(2, "alex"), (3, "sam")] {
        let player = Player::new(
            id,
            name.into(),
            Vec3::new(4.5, 2.2, 4.5),
            Default::default(),
        );
        world_map.players.insert(id, player);
    }
    mods.events(&mut world_map);
    let alex = world_map.players.get_mut(&2).unwrap();
    alex.hurt(100, DamageSource::Player(1));
    assert_eq!(alex.death_cause, Some(DeathCause::Slain(1)));
    mods.events(&mut world_map);
    // queued, and respawned within the tick
    world_map
        .players
        .get_mut(&3)
        .unwrap()
        .hurt(100, DamageSource::Player(2));
    world_map.mod_events.push(ModEvent::Died {
        player: 3,
        killer: Some(2),
    });
    world_map.players.get_mut(&3).unwrap().respawn(Vec3::ZERO);
    world_map.mod_events.push(ModEvent::Respawned(3));
    mods.events(&mut world_map);

    assert_eq!(
        heard(&mut mods, &mut world_map),
        "died 2 by 1, died 3 by 2, respawned 3"
    );
}

#[test]
fn no_event_is_queued_while_no_mod_asks_for_it() {
    let (_tmp, _, mut world_map) = probe_and_world();
    let mut mods = Mods::start(None, Default::default());
    world_map.mod_events.players = true;
    world_map.mod_events.blocks = true;

    mods.events(&mut world_map);
    world_map.mod_events.push(ModEvent::Joined(1));
    world_map.mod_events.push(ModEvent::BlockPlaced {
        player: 1,
        pos: IVec3::ZERO,
        block: BlockId::Stone,
    });

    assert!(world_map.mod_events.queue.is_empty());
}

/// A mod reads the accessory slots of a player, lends it a loadout that locks them, sets a slot
/// and gives the player's own back; `clear_inventory` leaves the accessories, `count_item` and
/// `take_item` see them; an accessory a pack declares in its content grants its move.
#[test]
fn a_mod_lends_a_loadout_and_the_players_own_accessories_come_back() {
    use shared::players::accessories::{
        passive_slots, AccessoryMove, ACTIVE_SLOT, BACK_SLOT, PASSIVE_SLOT_START,
    };
    let (_tmp, mut mods, mut world_map) = probe_and_world();
    let mut probe = |line: &str, world_map: &mut ServerWorldMap| {
        mods.run_command(&format!("probe {line}"), 1, world_map)
            .expect("the probe runs")
    };
    let n = |item: ItemId| item.index().to_string();
    let one = |item: ItemId| shared::world::ItemStack {
        item_id: item,
        item_type: item.get_default_type(),
        nb: 1,
    };
    // Its own: the Veil Wings, and the ice axes
    {
        let inventory = &mut world_map.players.get_mut(&1).unwrap().inventory;
        inventory.inner.insert(BACK_SLOT, one(ItemId::VeilWings));
        inventory
            .inner
            .insert(PASSIVE_SLOT_START, one(ItemId::IceAxe));
        inventory.inner.insert(3, one(ItemId::Stone));
    }
    assert_eq!(
        probe("accessories", &mut world_map),
        format!(
            "{} - {},-,-,- 2 false",
            n(ItemId::VeilWings),
            n(ItemId::IceAxe)
        )
    );
    // `clear` empties the inventory, never the accessories
    assert_eq!(probe("clear", &mut world_map), "ok");
    let inventory = &world_map.players[&1].inventory;
    assert!(!inventory.inner.contains_key(&3));
    assert_eq!(inventory.inner.len(), 2, "the wings and the axes stay");
    assert_eq!(
        probe("count-item ice_axe", &mut world_map),
        "1",
        "worn, counted"
    );

    // A loadout of four passives, the pack's crampons among them: the four slots open
    let crampons = ItemId::from_name("probe_crampons").expect("the probe's accessory");
    assert_eq!(
        probe(
            "lock knee_pads slide_greaves grip_gloves probe_crampons",
            &mut world_map
        ),
        "true"
    );
    assert_eq!(
        probe("accessories", &mut world_map),
        format!(
            "- - {},{},{},{} 4 true",
            n(ItemId::KneePads),
            n(ItemId::SlideGreaves),
            n(ItemId::GripGloves),
            n(crampons)
        )
    );
    let player = &world_map.players[&1];
    assert!(player.may(AccessoryMove::WallKick), "the pack's accessory");
    assert!(!player.may(AccessoryMove::Climb), "the own axes are aside");
    assert_eq!(probe("count-item ice_axe", &mut world_map), "0");

    // Locked, the mod may still set a slot: the grapple in the active slot, a lent piece gone
    assert_eq!(
        probe("set-accessory 1 chain_grapple", &mut world_map),
        "true"
    );
    assert_eq!(probe("set-accessory 2 none", &mut world_map), "true");
    assert_eq!(
        probe("set-accessory 0 chain_grapple", &mut world_map),
        "false"
    );
    assert_eq!(probe("set-accessory 6 knee_pads", &mut world_map), "false");
    assert_eq!(
        probe("set-accessory 3 grip_gloves", &mut world_map),
        "false",
        "worn"
    );
    let inventory = &world_map.players[&1].inventory;
    assert_eq!(inventory.active(), Some(ItemId::ChainGrapple));
    assert!(
        !inventory
            .inner
            .values()
            .any(|stack| stack.item_id == ItemId::KneePads),
        "the lent knee pads are gone, not given"
    );
    // `equip` while locked replaces a lent piece without giving it
    assert_eq!(probe("equip light_tether", &mut world_map), "true");
    assert!(!world_map.players[&1]
        .inventory
        .inner
        .values()
        .any(|stack| stack.item_id == ItemId::ChainGrapple));
    // `take_item` takes from the accessory slots, lent or not
    assert_eq!(probe("take-item grip_gloves 5", &mut world_map), "1");
    assert!(world_map.players[&1].inventory.accessories_locked());
    // A loadout that does not fit changes nothing
    assert_eq!(probe("lock elytra storm_wings", &mut world_map), "false");
    assert_eq!(probe("lock stone", &mut world_map), "false");

    // Given back: its own, unlocked
    assert_eq!(probe("unlock", &mut world_map), "true");
    assert_eq!(probe("unlock", &mut world_map), "false", "nothing lent");
    let inventory = &world_map.players[&1].inventory;
    assert!(!inventory.accessories_locked());
    let worn: Vec<_> = [BACK_SLOT, ACTIVE_SLOT]
        .into_iter()
        .chain(passive_slots())
        .filter_map(|slot| Some((slot, inventory.inner.get(&slot)?.item_id)))
        .collect();
    assert_eq!(
        worn,
        [
            (BACK_SLOT, ItemId::VeilWings),
            (PASSIVE_SLOT_START, ItemId::IceAxe)
        ]
    );
    // Unlocked, a piece taken off goes to the inventory
    assert_eq!(probe("set-accessory 0 none", &mut world_map), "true");
    assert_eq!(probe("count-item veil_wings", &mut world_map), "1");
    assert!(!world_map.players[&1]
        .inventory
        .inner
        .contains_key(&BACK_SLOT));
}

#[test]
fn a_mod_reads_and_changes_the_players() {
    let (_tmp, mut mods, mut world_map) = probe_and_world();
    let mut probe = |line: &str, world_map: &mut ServerWorldMap| {
        mods.run_command(&format!("probe {line}"), 1, world_map)
            .expect("the probe runs")
    };

    assert_eq!(probe("account", &mut world_map), "none", "not in hub mode");
    let account = uuid::Uuid::from_u128(0x1234);
    world_map.accounts.insert(1, account);
    assert_eq!(probe("account", &mut world_map), account.to_string());

    assert_eq!(probe("tp 10 20.5 -30", &mut world_map), "ok");
    let steve = &world_map.players[&1];
    let feet = steve.position - Vec3::Y * shared::players::PLAYER_HEIGHT / 2.0;
    assert!(feet.distance(Vec3::new(10.0, 20.5, -30.0)) < 1e-4, "{feet}");
    assert_eq!(probe("tp 1e10 0 0", &mut world_map), "not teleported");

    assert_eq!(probe("health", &mut world_map), "20");
    assert_eq!(probe("set-health 7", &mut world_map), "ok");
    assert_eq!(world_map.players[&1].health, 7);
    probe("set-health 99", &mut world_map);
    assert_eq!(probe("health", &mut world_map), "20", "at most 20");

    world_map.players.get_mut(&1).unwrap().saturation = 5.0;
    assert_eq!(probe("hunger 3", &mut world_map), "ok");
    assert_eq!(world_map.players[&1].food, 3);
    assert_eq!(world_map.players[&1].saturation, 3.0);
    probe("hunger 300", &mut world_map);
    assert_eq!(world_map.players[&1].food, 20);

    world_map
        .players
        .get_mut(&1)
        .unwrap()
        .inventory
        .add_item_to_inventory(shared::world::ItemStack {
            item_id: ItemId::Stone,
            item_type: ItemId::Stone.get_default_type(),
            nb: 5,
        });
    assert_eq!(probe("clear", &mut world_map), "ok");
    assert!(world_map.players[&1].inventory.inner.is_empty());

    assert_eq!(probe("mode", &mut world_map), "survival");
    assert_eq!(probe("mode adventure", &mut world_map), "ok");
    assert_eq!(world_map.players[&1].game_mode, GameMode::Adventure);
    assert_eq!(probe("mode", &mut world_map), "adventure");

    assert_eq!(probe("spawn-at 5 6 7", &mut world_map), "ok");
    assert_eq!(world_map.mod_spawns[&1], Vec3::new(5.0, 6.0, 7.0));
    probe("spawn-at none", &mut world_map);
    assert!(world_map.mod_spawns.is_empty());

    // a team keeps its players from hurting each other; none, or an empty name, is no team
    world_map.players.insert(
        2,
        Player::new(2, "alex".into(), Vec3::ZERO, Default::default()),
    );
    assert_eq!(probe("team", &mut world_map), "none");
    assert_eq!(probe("team red", &mut world_map), "ok");
    assert_eq!(world_map.duels.team(1), Some("red"));
    assert_eq!(probe("team", &mut world_map), "red");
    assert!(world_map.duels.may_hurt(1, 2));
    world_map.duels.set_team(2, Some("red".into()));
    assert!(!world_map.duels.may_hurt(1, 2), "friendly fire");
    assert!(!world_map.duels.may_hurt(2, 1));
    probe("team none", &mut world_map);
    assert_eq!(world_map.duels.team(1), None);
    assert!(world_map.duels.may_hurt(1, 2));
    world_map.players.remove(&2);

    // a piece of armour goes on in its slot, and the one it replaces into the inventory
    let helmet = shared::players::armour::ArmourPiece::Helmet.slot();
    assert_eq!(probe("equip iron_helmet", &mut world_map), "true");
    assert_eq!(
        world_map.players[&1].inventory.inner[&helmet].item_id,
        ItemId::IronHelmet
    );
    assert_eq!(probe("equip leather_helmet", &mut world_map), "true");
    let inventory = &world_map.players[&1].inventory.inner;
    assert_eq!(inventory[&helmet].item_id, ItemId::LeatherHelmet);
    assert_eq!(
        inventory
            .iter()
            .filter(|(slot, stack)| **slot != helmet && stack.item_id == ItemId::IronHelmet)
            .count(),
        1
    );
    assert_eq!(probe("equip stone", &mut world_map), "false", "no armour");
    // the wings go on the back, not in the chest slot
    assert_eq!(probe("equip elytra", &mut world_map), "true");
    let inventory = &world_map.players[&1].inventory;
    assert_eq!(
        inventory.wings(),
        Some(shared::players::wings::WingKind::Ember)
    );
    let chest = shared::players::armour::ArmourPiece::Chestplate.slot();
    assert!(!inventory.inner.contains_key(&chest));
    // the grapple in the active slot, the ice axes in a free passive slot, once
    assert_eq!(probe("equip chain_grapple", &mut world_map), "true");
    assert_eq!(probe("equip ice_axe", &mut world_map), "true");
    assert_eq!(
        probe("equip ice_axe", &mut world_map),
        "true",
        "already worn"
    );
    let inventory = &world_map.players[&1].inventory;
    assert_eq!(inventory.active(), Some(ItemId::ChainGrapple));
    let axes = |inventory: &shared::players::Inventory| {
        shared::players::accessories::passive_slots()
            .filter(|slot| {
                inventory
                    .inner
                    .get(slot)
                    .is_some_and(|stack| stack.item_id == ItemId::IceAxe)
            })
            .count()
    };
    assert_eq!(axes(inventory), 1);
    assert!(!inventory
        .inner
        .iter()
        .any(|(slot, stack)| *slot < 36 && stack.item_id == ItemId::IceAxe));
    assert_eq!(probe("respawn", &mut world_map), "false", "alive");

    // 0 kills, as the void does; a dead player is left dead
    assert_eq!(probe("set-health 0", &mut world_map), "ok");
    assert!(world_map.players[&1].is_dead());
    probe("set-health 10", &mut world_map);
    assert!(world_map.players[&1].is_dead());
    assert_eq!(probe("equip iron_helmet", &mut world_map), "false", "dead");

    // a dead player brought back where it respawns, as by its click on Respawn
    probe("spawn-at 5 6 7", &mut world_map);
    world_map.mod_events.queue.clear();
    world_map.mod_events.players = true;
    assert_eq!(probe("respawn", &mut world_map), "true");
    let steve = &world_map.players[&1];
    assert!(!steve.is_dead());
    assert_eq!(steve.health, 20);
    let feet = steve.position - Vec3::Y * shared::players::PLAYER_HEIGHT / 2.0;
    assert!(feet.distance(Vec3::new(5.0, 6.0, 7.0)) < 1e-4, "{feet}");
    assert_eq!(world_map.mod_events.queue, vec![ModEvent::Respawned(1)]);
}

#[test]
fn a_mob_of_a_kind_of_a_mod_hands_it_its_right_clicks_and_a_mod_sets_the_time_of_day() {
    let (_tmp, mut mods, mut world_map) = probe_and_world();
    // the server's simulation hands the clicks on the kinds the mods registered
    mods.mark_events(&mut world_map.mod_events);
    assert_eq!(world_map.mod_events.mobs, [shared::world::MobKind::Sheep]);
    let sheep =
        shared::world::ServerMob::new(shared::world::MobKind::Sheep, Vec3::new(2.5, 1.0, 2.5));
    world_map.mobs.insert(9, sheep);
    mods.use_mob(1, 9, &mut world_map);
    // a mob gone is nobody's
    mods.use_mob(1, 10, &mut world_map);
    let events = heard(&mut mods, &mut world_map);
    let kind = shared::world::MobKind::Sheep.index();
    assert!(
        events.ends_with(&format!("use-mob 1 {kind}, trade true")),
        "{events}"
    );
    assert_eq!(events.matches("use-mob").count(), 1, "{events}");
    // the mod opened a trade with it, which the trade system then tells the player
    assert_eq!(world_map.trades.open.get(&1), Some(&9));

    // a world with a lair of its own has its Ember Mother: none is summoned
    let answer = mods.run_command("probe summon 2 2 2", 1, &mut world_map);
    assert_eq!(answer.as_deref(), Some("none"));

    // the time of day, taken modulo a day, which the daylight system then sets
    let answer = mods.run_command("probe time 24500", 1, &mut world_map);
    assert_eq!(answer.as_deref(), Some("ok"));
    assert_eq!(world_map.day_time_asked, Some(500));
    // off the network, no Game Night
    let answer = mods.run_command("probe night", 1, &mut world_map);
    assert_eq!(answer.as_deref(), Some("unavailable"));
}

#[test]
fn an_item_of_a_mod_hands_its_right_clicks_to_it_until_its_cooldown() {
    let (_tmp, mut mods, mut world_map) = probe_and_world();
    // the server's simulation hands the clicks of the items the mods registered
    mods.mark_events(&mut world_map.mod_events);
    assert_eq!(world_map.mod_events.items, [ItemId::Stick]);
    let used = UsedItem {
        item: ItemId::Stick,
        target: Some(IVec3::new(1, 2, 3)),
        against: Some(IVec3::new(1, 3, 3)),
    };
    let stick = ItemId::Stick.index();

    mods.use_item(1, used, &mut world_map);
    mods.use_item(
        1,
        UsedItem {
            item: ItemId::Stone,
            ..used
        },
        &mut world_map,
    );
    assert_eq!(
        heard(&mut mods, &mut world_map),
        format!("use-item 1 {stick} 1 2 3 1 3 3")
    );

    // a cooldown of 40 ticks set at 100: no use until 140
    mods.set_now(100);
    let answer = mods.run_command("probe cooldown stick 40", 1, &mut world_map);
    assert_eq!(answer.as_deref(), Some("ok"));
    mods.set_now(139);
    mods.use_item(
        1,
        UsedItem {
            target: None,
            against: None,
            ..used
        },
        &mut world_map,
    );
    assert!(
        !heard(&mut mods, &mut world_map).contains("none"),
        "cooling down"
    );
    mods.set_now(140);
    mods.use_item(
        1,
        UsedItem {
            target: None,
            against: None,
            ..used
        },
        &mut world_map,
    );
    assert!(heard(&mut mods, &mut world_map).ends_with(&format!("use-item 1 {stick} none none")));

    let stone = ItemId::Stone.index();
    let item_of = |block: &str, mods: &mut Mods, world_map: &mut ServerWorldMap| {
        mods.run_command(&format!("probe item-of {block}"), 1, world_map)
    };
    assert_eq!(
        item_of("stone", &mut mods, &mut world_map),
        Some(stone.to_string())
    );
    assert_eq!(
        item_of("water", &mut mods, &mut world_map).as_deref(),
        Some("none")
    );
    // the light an item gives held: its block's, none for an item that places none
    for (item, light) in [("torch", "14"), ("stone", "0"), ("stick", "0")] {
        let line = format!("probe item-light {item}");
        let answer = mods.run_command(&line, 1, &mut world_map);
        assert_eq!(answer.as_deref(), Some(light), "{item}");
    }
}

#[test]
fn a_mod_fills_and_copies_boxes_and_gives_effects_launches_and_zones() {
    let (_tmp, mut mods, mut world_map) = probe_and_world();
    let mut probe = |line: &str, world_map: &mut ServerWorldMap| {
        mods.run_command(&format!("probe {line}"), 1, world_map)
            .expect("the probe runs")
    };

    assert_eq!(probe("world-fill 0 0 0 3 1 3 stone", &mut world_map), "32");
    assert_eq!(
        block_at(&world_map, IVec3::new(3, 1, 3)),
        Some(BlockId::Stone)
    );
    assert_eq!(probe("world-copy 0 0 0 3 1 3 10 0 0", &mut world_map), "32");
    assert_eq!(
        block_at(&world_map, IVec3::new(13, 1, 3)),
        Some(BlockId::Stone)
    );
    assert_eq!(
        probe("world-fill 0 0 0 100 100 100 stone", &mut world_map),
        "0",
        "too big"
    );
    assert_eq!(probe("world-fill 0 0 0 3 1 3 air", &mut world_map), "32");
    assert_eq!(block_at(&world_map, IVec3::ZERO), None);

    probe("launch 0 12 0", &mut world_map);
    assert_eq!(world_map.players[&1].velocity, Vec3::new(0.0, 12.0, 0.0));
    probe("effect jump-boost 2 100", &mut world_map);
    probe("effect swiftness 1 100", &mut world_map);
    let effects = &world_map.players[&1].effects;
    assert_eq!(
        effects.level(shared::players::effects::EffectKind::JumpBoost),
        2
    );
    assert_eq!(
        effects.level(shared::players::effects::EffectKind::Swiftness),
        1
    );
    probe("clear-effects", &mut world_map);
    assert!(world_map.players[&1].effects.is_empty());

    assert_eq!(
        probe("zones 0 0 0 4 4 4 10 0 10 12 2 12", &mut world_map),
        "ok"
    );
    let steve = &world_map.players[&1];
    assert!(steve.may_build_at(IVec3::new(11, 1, 11)));
    assert!(!steve.may_build_at(IVec3::new(5, 0, 0)));
    probe("zones none", &mut world_map);
    assert!(world_map.players[&1].may_build_at(IVec3::new(5, 0, 0)));

    assert_eq!(probe("set-slot 2 stone 10", &mut world_map), "true");
    assert_eq!(world_map.players[&1].inventory.inner[&2].nb, 10);
    probe("select-slot 2", &mut world_map);
    assert_eq!(world_map.players[&1].hotbar_slot, 2);
    // the off hand, read back
    assert_eq!(probe("off-hand", &mut world_map), "none");
    assert_eq!(probe("set-slot 36 torch 3", &mut world_map), "true");
    let torch = ItemId::Torch.index().to_string();
    assert_eq!(probe("off-hand", &mut world_map), torch);
    assert_eq!(probe("tp-facing 4 5 6 180 0", &mut world_map), "true");
    let forward = world_map.players[&1].camera_transform.forward();
    assert!(forward.z > 0.99, "a yaw of 180 looks toward +z: {forward}");
}

#[test]
fn a_mod_sets_the_rules_of_the_world_and_reads_those_of_the_operators() {
    let (_tmp, mut mods, mut world_map) = probe_and_world();
    let mut rules = WorldRules::default();

    let mut probe = |line: &str, mods: &mut Mods| {
        mods.run_command(&format!("probe {line}"), 1, &mut world_map)
            .expect("the probe runs")
    };
    assert_eq!(probe("rule hunger", &mut mods), "true");
    assert_eq!(probe("rule hunger false", &mut mods), "true");
    assert_eq!(probe("rule hunger", &mut mods), "false", "read at once");
    assert_eq!(
        probe("rule flight false", &mut mods),
        "false",
        "no such rule"
    );
    assert_eq!(probe("rule flight", &mut mods), "none");
    assert!(rules.hunger, "the server's, until the end of the tick");

    mods.sync_rules(&mut rules);
    assert!(!rules.hunger);
    assert_eq!(rules.get("pvp"), Some(true));

    // `/gamerule`
    rules.pvp = false;
    mods.sync_rules(&mut rules);
    assert_eq!(probe("rule pvp", &mut mods), "false");
    assert!(!rules.hunger, "a change is applied once");
}

#[test]
fn a_command_for_all_is_open_to_every_player() {
    let (_tmp, mods, _) = probe_and_world();
    assert!(mods.is_open_command("probe-open"));
    assert!(!mods.is_open_command("probe"));
    assert!(!mods.is_open_command("list"));
}

/// The hooks of the players and of the blocks, through a server: the join, a block placed and
/// broken, a death and the respawn where the mod said; and a rule the mod set, in force for the
/// operators' `/gamerule`.
#[test]
fn a_server_tells_the_mods_what_its_players_do() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    assert_eq!(client.ask("/probe events"), "joined 7");

    // a stone placed against the ground ahead, then broken
    assert_eq!(client.ask("/give stone 2"), "Gave 2 Stone");
    let position = client.land("the player on the ground");
    let camera = Transform::from_translation(position)
        .looking_at(position + Vec3::new(0., -1.6, -2.), Vec3::Y);
    let start = Instant::now();
    let ground = loop {
        if let Some(hit) = raycast::raycast(&client.world, &camera, &position, Default::default()) {
            break hit;
        }
        assert!(start.elapsed() < WAIT_TIMEOUT, "the ground never arrived");
        client.pump();
    };
    let placed = ground.position + ground.face.to_ivec3();
    // a click again while none took: on a loaded machine, a first click was seen to place
    // nothing in 20 s
    let start = Instant::now();
    loop {
        client.right_click(camera);
        let clicked = Instant::now();
        while clicked.elapsed() < Duration::from_secs(3)
            && client.world.get_block(placed).map(|block| block.id) != Some(BlockId::Stone)
        {
            client.pump();
        }
        if client.world.get_block(placed).map(|block| block.id) == Some(BlockId::Stone) {
            break;
        }
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "timed out waiting for the stone placed"
        );
    }
    // by hand, the stone (7.5 s, as in Minecraft) and maybe what is behind it
    client.input((0..90).map(|_| PlayerFrameInput {
        delta_ms: 100,
        inputs: [NetworkAction::LeftClick].into(),
        camera,
        ..Default::default()
    }));
    client.wait_for_world("the stone broken", |world| {
        world.get_block(placed).is_none()
    });
    let stone = BlockId::Stone.index();
    let (x, y, z) = (placed.x, placed.y, placed.z);
    let told = client.ask("/probe events");
    let expected = format!("joined 7, placed {x} {y} {z} {stone} 7, broken {x} {y} {z} {stone} 7");
    assert!(told.starts_with(&expected), "{told}");

    // killed by the mod, back where it said
    assert_eq!(client.ask("/probe spawn-at 0.5 90 0.5"), "ok");
    assert_eq!(client.ask("/probe set-health 0"), "ok");
    client.wait_for_player("the death", |m| match m {
        update if update.health == 0 => Some(()),
        _ => None,
    });
    // the updates from before the death
    client.inbox.clear();
    client.send(ClientToServerMessage::Respawn);
    let back = client.wait_for_player("the respawn", |m| match m {
        update if update.health > 0 => Some(update.movement.position),
        _ => None,
    });
    let feet = back - Vec3::Y * shared::players::PLAYER_HEIGHT / 2.0;
    assert!(feet.distance(Vec3::new(0.5, 90.0, 0.5)) < 0.5, "{feet}");
    let told = client.ask("/probe events");
    assert!(told.ends_with("died 7 by none, respawned 7"), "{told}");

    // a rule the mod set is the server's from the next tick
    assert_eq!(client.ask("/probe rule hunger false"), "true");
    assert_eq!(client.ask("/gamerule hunger"), "hunger is false");
    client.exit(server);
}

/// A command of a mod is an operator's, but one it registered for all.
#[test]
fn a_player_who_is_no_operator_runs_the_commands_for_all_only() {
    let (_tmp, paths) = game_folder();
    let socket =
        server::acquire_local_ephemeral_udp_socket(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
    let addr = socket.local_addr().unwrap();
    let config = GameServerConfig {
        world_name: "hooked".to_string(),
        is_solo: false,
        solo_host: None,
        saves: None,
        max_render_distance: 2,
        max_players: shared::MAX_PLAYERS,
        new_world: Default::default(),
        auth: Default::default(),
        content: ContentSource::Files,
        mods: ModSource::Packs,
    };
    let server = thread::spawn(move || server::init(socket, config, paths).unwrap());
    let mut client = TestClient::join(addr, "visitor");

    assert_eq!(
        client.ask("/probe count"),
        "You must be an operator to use /probe"
    );
    assert_eq!(client.ask("/probe-open"), "open");
    // a dedicated server does not stop when its last player leaves
    drop(client);
    drop(server);
}

/// A player who leaves with `Exit`, as the game does for `/lobby` and `/play`, has left for the
/// mods too: a mini-game that still counts it deals it no waiting room when it comes back.
#[test]
fn a_mod_is_told_of_a_player_who_leaves_a_dedicated_server_with_exit() {
    let (_tmp, paths) = game_folder();
    std::fs::write(
        paths.game_folder_path.join(server::OPS_FILE),
        r#"["prober"]"#,
    )
    .unwrap();
    let socket =
        server::acquire_local_ephemeral_udp_socket(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
    let addr = socket.local_addr().unwrap();
    let config = GameServerConfig {
        world_name: "hooked".to_string(),
        is_solo: false,
        solo_host: None,
        saves: None,
        max_render_distance: 2,
        max_players: shared::MAX_PLAYERS,
        new_world: Default::default(),
        auth: Default::default(),
        content: ContentSource::Files,
        mods: ModSource::Packs,
    };
    let server = thread::spawn(move || server::init(socket, config, paths).unwrap());
    let mut prober = TestClient::join(addr, "prober");
    let mut visitor = TestClient::join_as(addr, "visitor", 8);
    assert_eq!(prober.ask("/probe events"), "joined 7, joined 8");

    visitor.send(ClientToServerMessage::Exit);
    let start = Instant::now();
    while !visitor.client.is_disconnected() {
        assert!(start.elapsed() < WAIT_TIMEOUT, "the visitor never left");
        visitor.pump();
    }
    // the mods hear of it within a few ticks
    let start = Instant::now();
    loop {
        let told = prober.ask("/probe events");
        if told == "joined 7, joined 8, left 8" {
            break;
        }
        assert!(start.elapsed() < WAIT_TIMEOUT, "{told}");
    }
    // a dedicated server does not stop when its last player leaves
    drop(prober);
    drop(server);
}

/// The hub's answer to a request of the network for the probe's tests: the first place asked
/// is starting (202), then given, with a connect token; the results credit 10 coins.
fn network_hub() -> testing::FakeHub {
    let queued = std::sync::atomic::AtomicU32::new(0);
    testing::FakeHub::start(move |route| {
        match route {
        "POST /v1/network/queue" => {
            if queued.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 0 {
                (202, r#"{"state":"starting"}"#.into())
            } else {
                let token = rustcraft_protocol::netcode::encode_token(&[1, 2, 3]);
                (
                    200,
                    format!(r#"{{"host":"203.0.113.5","port":25002,"connect_token":"{token}"}}"#),
                )
            }
        }
        "POST /v1/network/lobby" => (503, r#"{"error":"full","message":"Full."}"#.into()),
        "PUT /v1/network/phase" => (204, String::new()),
        "POST /v1/network/results" => (
            200,
            format!(r#"{{"credited":[{{"account":"{STEVE}","coins":10}}]}}"#),
        ),
        "GET /v1/network/games" => (
            200,
            r#"[{"id":"floor","name":"Collapse","min_players":2,"max_players":12,"players":0,"instances":0}]"#.into(),
        ),
        route if route.starts_with("GET /v1/network/profiles/") => (
            200,
            r#"{"coins":42,"played":3,"wins":1,"games":[]}"#.into(),
        ),
        _ => (404, r#"{"error":"not_found","message":"No."}"#.into()),
    }
    })
}

/// `request` without its blanks, whatever the layout of its JSON.
fn compact(request: &str) -> String {
    request.split_whitespace().collect()
}

/// The account of the player of `probe_and_world`.
const STEVE: uuid::Uuid = uuid::Uuid::from_u128(0x5735);

/// `probe_and_world`, on a server of the official network, `instance`, whose hub is `url`; the
/// player has its account.
fn probe_on_network(
    url: &str,
    instance: NetworkInstance,
) -> (tempfile::TempDir, Mods, ServerWorldMap) {
    let (tmp, _, mut world_map) = probe_and_world();
    let content = tmp.path().join("assets").join("content");
    let link = RealmLink::new(url, uuid::Uuid::nil(), "s3cret".into());
    let handle = NetworkHandle::new(link, instance, Duration::from_millis(20));
    let mods = Mods::start_on_network(
        Some(&content),
        &[],
        Some(handle),
        Default::default(),
        0,
        &WorldGenSettings::default(),
    )
    .unwrap();
    world_map.accounts.insert(1, STEVE);
    (tmp, mods, world_map)
}

/// Hands the answers of the hub to the mods until what the probe heard holds `what`.
fn wait_heard(
    mods: &mut Mods,
    world_map: &mut ServerWorldMap,
    transfers: &mut PendingTransfers,
    what: &str,
) -> String {
    let start = Instant::now();
    loop {
        mods.network_answers(world_map, transfers);
        let heard = heard(mods, world_map);
        if heard.contains(what) {
            return heard;
        }
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "never heard {what}: {heard}"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_mod_of_the_network_queues_a_player_who_is_sent_and_reports_once() {
    let hub = network_hub();
    let (_tmp, mut mods, mut world_map) =
        probe_on_network(&hub.url, NetworkInstance::Game("floor".into()));
    let mut transfers = PendingTransfers::with_tokens();
    let mut probe = |line: &str, world_map: &mut ServerWorldMap| {
        mods.run_command(&format!("probe {line}"), 1, world_map)
            .expect("the probe runs")
    };
    assert_eq!(probe("net", &mut world_map), "game floor");

    // The instance starts: the host asks again by itself, then sends the player
    assert_eq!(probe("queue floor", &mut world_map), "ok");
    assert_eq!(
        probe("queue floor", &mut world_map),
        "a place was already asked for this player"
    );
    let heard = wait_heard(
        &mut mods,
        &mut world_map,
        &mut transfers,
        "queue-result 1 sent",
    );
    assert!(
        heard.contains("queue-result 1 starting, queue-result 1 sent"),
        "{heard}"
    );
    let [transfer] = transfers.pending() else {
        panic!("one transfer: {:?}", transfers.pending());
    };
    assert_eq!(
        (transfer.client, transfer.address.as_str()),
        (1, "203.0.113.5:25002")
    );
    assert_eq!(transfer.connect_token.as_deref(), Some(&[1u8, 2, 3][..]));
    let queued: Vec<String> = hub
        .requests("POST /v1/network/queue")
        .iter()
        .map(|r| compact(r))
        .collect();
    assert_eq!(queued.len(), 2, "{queued:?}");
    assert!(queued[0]
        .to_lowercase()
        .contains("authorization:realms3cret"));
    assert!(
        queued[0].contains(&format!(r#""account":"{STEVE}""#)),
        "{}",
        queued[0]
    );
    assert!(queued[0].contains(r#""game":"floor""#), "{}", queued[0]);

    // A full network is told as such, and the player may be queued again
    let mut probe = |line: &str, world_map: &mut ServerWorldMap| {
        mods.run_command(&format!("probe {line}"), 1, world_map)
            .expect("the probe runs")
    };
    assert_eq!(probe("lobby", &mut world_map), "ok");
    wait_heard(
        &mut mods,
        &mut world_map,
        &mut transfers,
        "queue-result 1 full",
    );

    // The phase, the results once, the profile and the catalogue
    let mut probe = |line: &str, world_map: &mut ServerWorldMap| {
        mods.run_command(&format!("probe {line}"), 1, world_map)
            .expect("the probe runs")
    };
    assert_eq!(probe("phase playing", &mut world_map), "ok");
    assert_eq!(probe("report", &mut world_map), "ok");
    assert_eq!(
        probe("report", &mut world_map),
        "the results of this round were already reported"
    );
    assert_eq!(probe("profile", &mut world_map), "ok");
    assert_eq!(probe("games", &mut world_map), "ok");
    wait_heard(
        &mut mods,
        &mut world_map,
        &mut transfers,
        &format!("report-result {STEVE}:10"),
    );
    wait_heard(
        &mut mods,
        &mut world_map,
        &mut transfers,
        "profile-result 1 42 coins 1 wins",
    );
    wait_heard(
        &mut mods,
        &mut world_map,
        &mut transfers,
        "games-result floor",
    );
    let results: Vec<String> = hub
        .requests("POST /v1/network/results")
        .iter()
        .map(|r| compact(r))
        .collect();
    assert_eq!(results.len(), 1, "sent once: {results:?}");
    assert!(results[0].contains(r#""placement":1"#), "{}", results[0]);
    assert!(results[0].contains(r#""time_ms":1234"#), "{}", results[0]);
    assert!(
        results[0].contains(r#""stats":{"kills":3}"#),
        "{}",
        results[0]
    );
    let phases: Vec<String> = hub
        .requests("PUT /v1/network/phase")
        .iter()
        .map(|r| compact(r))
        .collect();
    assert_eq!(phases.len(), 1, "{phases:?}");
    assert!(
        phases[0].contains(r#"{"phase":"playing","players":1}"#),
        "{}",
        phases[0]
    );
}

#[test]
fn the_network_is_unavailable_off_it_and_a_lobby_has_no_phase() {
    let (_tmp, mut mods, mut world_map) = probe_and_world();
    for (line, answer) in [
        ("net", "none"),
        ("queue floor", "unavailable"),
        ("lobby", "unavailable"),
        ("phase waiting", "unavailable"),
        ("report", "no account"),
        ("profile", "unavailable"),
        ("games", "unavailable"),
    ] {
        assert_eq!(
            mods.run_command(&format!("probe {line}"), 1, &mut world_map)
                .as_deref(),
            Some(answer),
            "/probe {line}"
        );
    }

    // nothing answers there: the requests are refused before they are sent
    let (_tmp, mut mods, mut world_map) =
        probe_on_network("http://127.0.0.1:1", NetworkInstance::Lobby);
    let mut probe = |line: &str, world_map: &mut ServerWorldMap| {
        mods.run_command(&format!("probe {line}"), 1, world_map)
            .expect("the probe runs")
    };
    assert_eq!(probe("net", &mut world_map), "lobby");
    assert_eq!(
        probe("phase playing", &mut world_map),
        "only a game instance has a phase"
    );
    assert_eq!(
        probe("report", &mut world_map),
        "only a game instance has results"
    );
    assert_eq!(
        probe("queue Not-A-Game", &mut world_map),
        "Not-A-Game is not the id of a game"
    );
    world_map.accounts.clear();
    assert_eq!(
        probe("queue floor", &mut world_map),
        "the player 1 has no account of the hub"
    );
}

/// A ghost through the whole server: the probe records a player who walks, then plays its ghost
/// to another player, whose client gets it, its frames each tick along the way walked and its
/// end, while the runner sees nothing of it.
#[test]
fn a_ghost_recorded_by_a_mod_plays_to_its_viewer_alone() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut runner = TestClient::join(addr, "Runner");
    let mut viewer = TestClient::join_as(addr, "Viewer", 8);
    let start = runner.land("the runner on the ground");

    // A walk forward (toward -z), a few inputs at a time, so that the ticks see it go, down a
    // corridor: the spawn of each new world differs, and a tree or a slope ahead stopped it
    assert_eq!(
        runner.ask("/probe fill -1 0 -16 1 3 -1 air -1 -1 -16 1 -1 -1 stone"),
        "ok"
    );
    assert_eq!(runner.ask("/probe record-start"), "true");
    let mut walked = 0;
    for _ in 0..30 {
        walked = runner.input((0..2).map(|_| PlayerFrameInput {
            delta_ms: 50,
            inputs: [NetworkAction::MoveForward].into(),
            ..Default::default()
        }));
        for _ in 0..8 {
            runner.pump();
            viewer.pump();
        }
    }
    let end = runner.wait_for_player("the walk", |m| match m {
        update if update.last_ack_time == walked => Some(update.movement.position),
        _ => None,
    });
    assert!(start.distance(end) > 3.0, "{start} to {end}");
    let stopped = runner.ask("/probe record-stop");
    let ghost: u64 = stopped
        .strip_prefix("ghost ")
        .and_then(|id| id.parse().ok())
        .unwrap_or_else(|| panic!("{stopped}"));
    let info = runner.ask(&format!("/probe ghost-info {ghost}"));
    let words: Vec<&str> = info.split(' ').collect();
    let (ticks, bytes): (u32, u32) = (words[1].parse().unwrap(), words[2].parse().unwrap());
    assert_eq!(words[0], "Runner", "{info}");
    assert!(ticks >= 20 && bytes < ticks * 12, "{info}");
    // the ghost's time is 0 where it set off, and later where it stopped
    let mut near = |at: Vec3| {
        let near = runner.ask(&format!(
            "/probe ghost-near {ghost} {} {} {}",
            at.x, at.y, at.z
        ));
        near.parse::<u32>().unwrap_or_else(|_| panic!("{near}"))
    };
    assert_eq!(near(start), 0);
    let stopped_at = near(end);
    assert!(stopped_at > 0 && stopped_at < ticks * 50, "{stopped_at}");

    let played = runner.ask(&format!("/probe ghost-play {ghost} 0 {} 8", 0x5FE1FF));
    let playback: u64 = played
        .strip_prefix("playback ")
        .and_then(|id| id.parse().ok())
        .unwrap_or_else(|| panic!("{played}"));
    let view = viewer.wait_for("the ghost", |m| match m {
        ServerToClientMessage::GhostStart(view) => Some(view.clone()),
        _ => None,
    });
    assert_eq!(
        (view.id, view.name.as_str(), view.color),
        (playback, "Runner", 0x5FE1FF)
    );
    let mut frames: Vec<GhostFrame> = Vec::new();
    while frames.len() < ticks as usize {
        frames.extend(viewer.wait_for("the ghost's frames", |m| match m {
            ServerToClientMessage::GhostFrames(frames) => Some(frames.clone()),
            _ => None,
        }));
    }
    assert!(frames.iter().all(|frame| frame.id == playback));
    let (first, last) = (frames[0].position, frames[ticks as usize - 1].position);
    assert!(first.distance(start) < 0.5, "{first} from {start}");
    assert!(last.distance(end) < 0.5, "{last} to {end}");
    assert!(frames[0].has(GhostFrame::ON_GROUND));
    viewer.wait_for("the ghost's end", |m| match m {
        ServerToClientMessage::GhostStop(id) if *id == playback => Some(()),
        _ => None,
    });
    runner.ask("/probe count");
    assert!(
        !runner.inbox.iter().any(|m| matches!(
            m,
            ServerToClientMessage::GhostStart(_) | ServerToClientMessage::GhostFrames(_)
        )),
        "the runner saw its ghost"
    );
    drop(viewer);
    runner.exit(server);
}

/// A ghost kept on the hub and brought back: the probe sends the run of its player with its
/// ghost, then asks for the record of the course, which the server holds once it comes, under
/// the account's name, and plays.
#[test]
fn a_ghost_is_kept_on_the_hub_and_loaded_back() {
    let kept = std::sync::Arc::new(std::sync::Mutex::new(None::<(String, String)>));
    let store = kept.clone();
    let hub = testing::FakeHub::start_with_bodies(move |route, body| match route {
        route if route.starts_with("PUT /v1/network/ghosts/") => {
            *store.lock().unwrap() = Some((route.to_string(), body.to_string()));
            (200, r#"{"best":true,"record":true}"#.into())
        }
        "GET /v1/network/ghosts/main/record" => match &*store.lock().unwrap() {
            Some((_, body)) => {
                let upload: serde_json::Value = serde_json::from_str(body).unwrap();
                let run = serde_json::json!({
                    "account": STEVE, "name": "Steve", "time_ms": upload["time_ms"],
                    "data": upload["data"],
                });
                (200, run.to_string())
            }
            None => (404, r#"{"error":"not_found","message":"No."}"#.into()),
        },
        _ => (404, r#"{"error":"not_found","message":"No."}"#.into()),
    });
    let (_tmp, mut mods, mut world_map) =
        probe_on_network(&hub.url, NetworkInstance::Game("course".into()));
    let mut transfers = PendingTransfers::with_tokens();
    let probe = |mods: &mut Mods, world_map: &mut ServerWorldMap, line: &str| {
        mods.run_command(&format!("probe {line}"), 1, world_map)
            .expect("the probe runs")
    };
    assert_eq!(
        probe(&mut mods, &mut world_map, "ghost-load main"),
        "request 1"
    );
    wait_heard(
        &mut mods,
        &mut world_map,
        &mut transfers,
        "ghost-loaded 1 none",
    );

    // Twenty ticks of a walk east, recorded
    assert_eq!(probe(&mut mods, &mut world_map, "record-start"), "true");
    let mut path = Vec::new();
    for tick in 0..20 {
        let player = world_map.players.get_mut(&1).unwrap();
        player.position.x = 1.5 + tick as f32 * 0.25;
        path.push(player.position);
        world_map.ghosts.tick(&world_map.players);
    }
    let stopped = probe(&mut mods, &mut world_map, "record-stop");
    let ghost = stopped.strip_prefix("ghost ").unwrap().to_string();
    assert_eq!(
        probe(
            &mut mods,
            &mut world_map,
            &format!("ghost-save {ghost} Main 1000")
        ),
        "Main is not the id of a course"
    );
    assert_eq!(
        probe(
            &mut mods,
            &mut world_map,
            &format!("ghost-save {ghost} main 1000")
        ),
        "ok"
    );
    wait_heard(
        &mut mods,
        &mut world_map,
        &mut transfers,
        &format!("ghost-saved main {STEVE} best true record true"),
    );
    let (route, body) = kept.lock().unwrap().clone().unwrap();
    assert_eq!(route, format!("PUT /v1/network/ghosts/main/{STEVE}"));
    assert!(compact(&body).contains(r#""time_ms":1000"#), "{body}");

    // The record comes back as a ghost of its own, which plays to another player
    assert_eq!(
        probe(&mut mods, &mut world_map, "ghost-load main"),
        "request 2"
    );
    let heard = wait_heard(&mut mods, &mut world_map, &mut transfers, "ghost-loaded 2 ");
    let loaded = heard.rsplit("ghost-loaded 2 ").next().unwrap();
    let words: Vec<&str> = loaded.split([' ', ',']).collect();
    assert_eq!(
        &words[1..4],
        [&STEVE.to_string(), "Steve", "1000"],
        "{heard}"
    );
    let loaded = words[0];
    assert_ne!(loaded, ghost, "a ghost of its own");
    assert_eq!(
        probe(&mut mods, &mut world_map, &format!("ghost-info {loaded}")),
        probe(&mut mods, &mut world_map, &format!("ghost-info {ghost}")).replace("steve", "Steve")
    );
    let viewer = Player::new(2, "alex".into(), Vec3::ZERO, Default::default());
    world_map.players.insert(2, viewer);
    let played = probe(
        &mut mods,
        &mut world_map,
        &format!("ghost-play {loaded} 0 0 2"),
    );
    assert!(played.starts_with("playback "), "{played}");
    let mut seen = Vec::new();
    for _ in 0..20 {
        for (player, message) in world_map.ghosts.tick(&world_map.players) {
            assert_eq!(player, 2);
            if let ServerToClientMessage::GhostFrames(frames) = message {
                seen.push(frames[0].position);
            }
        }
    }
    assert_eq!(seen.len(), 20);
    for (shown, walked) in seen.iter().zip(&path) {
        assert!(shown.distance(*walked) < 1.0 / 32.0, "{shown} for {walked}");
    }
    // off a game instance, a ghost is not kept
    let (_tmp, mut mods, mut world_map) =
        probe_on_network("http://127.0.0.1:1", NetworkInstance::Lobby);
    assert_eq!(
        probe(&mut mods, &mut world_map, "ghost-load main"),
        "only a game instance has ghosts"
    );
}

#[test]
fn a_shot_of_the_camera_is_sent_within_its_bounds_and_only_when_it_changed() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    // twice the same orbit, too long and too near; a path of too many keys; a point out of
    // the world, then nothing twice; the players; a line over the hotbar after them tells
    // they were all sent
    for _ in 0..2 {
        assert_eq!(client.ask("/probe shot orbit 100 0.2"), "ok");
    }
    assert_eq!(client.ask("/probe shot path 100 4"), "ok");
    assert_eq!(client.ask("/probe shot lost"), "ok");
    assert_eq!(client.ask("/probe shot -"), "ok");
    assert_eq!(client.ask("/probe shot players 3 4"), "ok");
    assert_eq!(client.ask("/probe actionbar done"), "ok");
    client.wait_for("the action bar", |m| match m {
        ServerToClientMessage::ModActionBar { text } => Some(text.clone()),
        _ => None,
    });
    let mut sent = Vec::new();
    client.inbox.retain(|m| match m {
        ServerToClientMessage::CameraShot(shot) => {
            sent.push(shot.clone());
            false
        }
        _ => true,
    });
    assert_eq!(sent.len(), 4, "{sent:?}");
    let orbit = sent[0].as_ref().unwrap();
    assert_eq!(orbit.seconds, 30.0, "30 seconds at most");
    assert!(
        matches!(orbit.subject, CameraSubjectView::Orbit { radius, .. } if radius == 1.0),
        "a block from its centre at least: {orbit:?}"
    );
    assert_eq!(orbit.caption.key, "probe.caption");
    match &sent[1].as_ref().unwrap().subject {
        CameraSubjectView::Path(keys) => assert_eq!(keys.len(), 64, "64 keys at most"),
        other => panic!("{other:?}"),
    }
    assert_eq!(sent[2], None, "a point out of the world: no shot");
    assert_eq!(
        sent[3].as_ref().unwrap().subject,
        CameraSubjectView::Players(vec![3, 4])
    );
    client.exit(server);
}

/// The replay of a moment: the player drawn as itself, with what it held and its blows, and the
/// blocks around it as they were, then as they are once it ends.
#[test]
fn a_mod_replays_a_moment_with_the_player_whole_and_the_world_as_it_was() {
    let (_tmp, mut mods, mut world_map) = probe_and_world();
    let probe = |mods: &mut Mods, world_map: &mut ServerWorldMap, line: &str| {
        mods.run_command(&format!("probe {line}"), 1, world_map)
            .expect("the probe runs")
    };
    let floor = IVec3::new(1, 1, 3);
    let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
    world_map.chunks.set_block(floor, stone);
    assert_eq!(probe(&mut mods, &mut world_map, "record-last 20"), "true");
    for tick in 0..10 {
        let player = world_map.players.get_mut(&1).unwrap();
        player.is_swinging = tick == 4;
        if tick == 6 {
            player.health -= 3;
        }
        if tick == 5 {
            // the block under it breaks
            world_map.chunks.remove_block(floor);
        }
        let chunks = &mut world_map.chunks;
        world_map
            .ghosts
            .tick_world(&world_map.players, Some(chunks));
    }
    let stopped = probe(&mut mods, &mut world_map, "record-stop");
    let ghost = stopped.strip_prefix("ghost ").unwrap().to_string();
    let viewer = Player::new(2, "alex".into(), Vec3::ZERO, Default::default());
    world_map.players.insert(2, viewer);
    let played = probe(
        &mut mods,
        &mut world_map,
        &format!("ghost-replay {ghost} 0 1 16739098 2"),
    );
    assert!(played.starts_with("playback "), "{played}");
    let (mut start, mut acts, mut blocks) = (None, 0, Vec::new());
    for _ in 0..12 {
        let chunks = &mut world_map.chunks;
        for (player, message) in world_map
            .ghosts
            .tick_world(&world_map.players, Some(chunks))
        {
            assert_eq!(player, 2);
            match message {
                ServerToClientMessage::GhostStart(view) => start = Some(view),
                ServerToClientMessage::GhostFrames(frames) => acts |= frames[0].acts,
                ServerToClientMessage::BlockUpdates(updates) => blocks.extend(updates.updates),
                _ => {}
            }
        }
    }
    let start = start.expect("the replay starts");
    assert_eq!(start.style, GhostStyle::Replay);
    assert_eq!(start.color, 0xFF6B1A);
    assert_eq!(acts & GhostFrame::SWINGING, GhostFrame::SWINGING);
    assert_eq!(acts & GhostFrame::HURT, GhostFrame::HURT);
    // the block as it was, then broken as it was
    let at_floor: Vec<_> = blocks.iter().filter(|u| u.position == floor).collect();
    assert_eq!(at_floor[0].block, Some(stone));
    assert_eq!(at_floor[1].block, None);
    assert_eq!(
        world_map.chunks.get_block(floor),
        None,
        "the world stays as it is"
    );
}

#[test]
fn a_shop_is_sent_within_its_bounds_when_it_opens_or_changed() {
    let (_tmp, paths) = game_folder();
    let (addr, server) = start_server(&paths);
    let mut client = TestClient::join(addr, "prober");
    // opened twice, too big; the same as an update; a smaller one as an update; a command that
    // cannot be one; closed again; a line over the hotbar after them tells they were all sent
    for _ in 0..2 {
        assert_eq!(client.ask("/probe shop buy 10 30"), "ok");
    }
    assert_eq!(client.ask("/probe shop-update buy 10 30"), "ok");
    assert_eq!(client.ask("/probe shop-update buy 1 2"), "ok");
    assert_eq!(client.ask("/probe shop Buy! 1 2"), "ok");
    assert_eq!(client.ask("/probe shop -"), "ok");
    assert_eq!(client.ask("/probe actionbar done"), "ok");
    client.wait_for("the action bar", |m| match m {
        ServerToClientMessage::ModActionBar { text } => Some(text.clone()),
        _ => None,
    });
    let mut sent = Vec::new();
    client.inbox.retain(|m| match m {
        ServerToClientMessage::Shop(shop) => {
            sent.push(shop.clone());
            false
        }
        _ => true,
    });
    assert_eq!(sent.len(), 4, "{sent:?}");
    for opened in &sent[..2] {
        let shop = opened.as_ref().unwrap();
        assert!(shop.open, "each opening is sent");
        assert_eq!(shop.command, "buy");
        assert_eq!(shop.tabs.len(), 8, "8 tabs at most");
        assert!(
            shop.tabs.iter().all(|tab| tab.offers.len() == 27),
            "27 offers a tab"
        );
        let offer = &shop.tabs[0].offers[1];
        assert_eq!((offer.id, offer.goods_count, offer.cost_count), (1, 2, 1));
        assert!(!offer.enabled);
    }
    let update = sent[2].as_ref().unwrap();
    assert!(!update.open, "an update opens nothing");
    assert_eq!((update.tabs.len(), update.tabs[0].offers.len()), (1, 2));
    assert_eq!(sent[3], None, "no shop of a command that cannot be one");
    client.exit(server);
}

#[test]
fn enchant_puts_an_enchantment_on_every_stack_that_can_carry_it() {
    let (_tmp, mut mods, mut world_map) = probe_and_world();
    let sword = ItemId::from_name("wooden_sword").unwrap();
    let dirt = ItemId::from_name("dirt").unwrap();
    let player = world_map.players.get_mut(&1).unwrap();
    for (slot, item) in [(0, sword), (5, sword), (6, dirt)] {
        player.inventory.inner.insert(
            slot,
            shared::world::ItemStack {
                item_id: item,
                item_type: item.get_default_type(),
                nb: 1,
            },
        );
    }
    let mut probe = |line: &str| {
        mods.run_command(&format!("probe {line}"), 1, &mut world_map)
            .expect("the probe runs")
    };
    assert_eq!(probe("enchant wooden_sword 9"), "enchanted 2");
    assert_eq!(probe("enchant dirt 1"), "enchanted 0", "dirt carries none");
    let sharpness = |world_map: &ServerWorldMap, slot: u32| {
        world_map.players[&1].inventory.inner[&slot]
            .item_type
            .enchantments()
            .level(shared::world::enchantments::Enchantment::Sharpness)
    };
    assert_eq!(
        (sharpness(&world_map, 0), sharpness(&world_map, 5)),
        (3, 3),
        "3 at most"
    );
    assert_eq!(
        mods.run_command("probe enchant wooden_sword 0", 1, &mut world_map)
            .as_deref(),
        Some("enchanted 2")
    );
    assert_eq!(sharpness(&world_map, 0), 0, "0 takes it away");
}

/// The last seconds of a player, for a replay: a recording that keeps its last ticks alone, played
/// at half speed, twice as long, eased between its samples.
#[test]
fn a_mod_records_the_last_ticks_of_a_player_and_plays_them_in_slow_motion() {
    let (_tmp, mut mods, mut world_map) = probe_and_world();
    let probe = |mods: &mut Mods, world_map: &mut ServerWorldMap, line: &str| {
        mods.run_command(&format!("probe {line}"), 1, world_map)
            .expect("the probe runs")
    };
    assert_eq!(probe(&mut mods, &mut world_map, "record-last 10"), "true");
    for tick in 0..30 {
        world_map.players.get_mut(&1).unwrap().position.x = 1.5 + tick as f32 * 0.25;
        world_map.ghosts.tick(&world_map.players);
    }
    // where it stands as the recording stops is its last sample
    world_map.players.get_mut(&1).unwrap().position.x = 1.5 + 30.0 * 0.25;
    let stopped = probe(&mut mods, &mut world_map, "record-stop");
    let ghost = stopped.strip_prefix("ghost ").unwrap().to_string();
    let info = probe(&mut mods, &mut world_map, &format!("ghost-info {ghost}"));
    assert_eq!(
        info.split(' ').nth(1),
        Some("10"),
        "its last 10 ticks: {info}"
    );

    let viewer = Player::new(2, "alex".into(), Vec3::ZERO, Default::default());
    world_map.players.insert(2, viewer);
    let played = probe(
        &mut mods,
        &mut world_map,
        &format!("ghost-play-at {ghost} 0 0.5 0 2"),
    );
    assert!(played.starts_with("playback "), "{played}");
    let mut seen = Vec::new();
    for _ in 0..19 {
        for (player, message) in world_map.ghosts.tick(&world_map.players) {
            assert_eq!(player, 2);
            if let ServerToClientMessage::GhostFrames(frames) = message {
                seen.push(frames[0].position.x);
            }
        }
    }
    // from where the last 10 ticks set off, an eighth of a block a tick
    let first = 1.5 + 21.0 * 0.25;
    assert_eq!(seen.len(), 19);
    for (tick, x) in seen.iter().enumerate() {
        assert!((x - (first + tick as f32 * 0.125)).abs() < 1e-3, "{seen:?}");
    }
    assert_eq!(
        probe(
            &mut mods,
            &mut world_map,
            &format!("ghost-play-at {ghost} 0 fast 0 2")
        ),
        "fast is no speed"
    );
}
