//! The bench (`docs/MINIGAMES.md`, "The bench"): a game of the official network played on this
//! computer, without the hub. The server runs the game's network pack in an ephemeral void
//! world, as the hub's realm agent starts an instance, and its calls to the hub go to a hub of
//! its own on the loopback (`BenchHub`), which keeps everything in memory, the ghosts in files.
//! So the server takes the same paths as on the network, and a `gameplay.wasm` saved again is
//! swapped in at once with the round's state (`mods::reload`).
//!
//! The bench hub sends a player that leaves the game to an address no server has
//! ([`BENCH_HOST_PREFIX`]`lobby`, or `<prefix><game>` for another game): a client in a session of
//! the bench takes it to mean back to its menu, or to that game.
//!
//! The bench plays the worlds of the content's packs too ([`BENCH_WORLD_PREFIX`]`<pack>`): a new
//! world of a random seed with the mods of the packs, its player in Creative at the rim of the
//! well the pack's worldgen dug around its place (`/locate <pack>`), looking into it. Each one
//! opened is made with the mods last built: a worldgen changed shows at once.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use bevy::log::{info, warn};
use bevy::math::{IVec2, IVec3, Vec3Swizzles};
use bevy::prelude::{App, Res, ResMut, Resource, Transform, Update};
use bevy_renet::RenetServer;
use rustcraft_protocol::api::{
    is_course_id, Credit, GameResult, GameStats, GhostRun, GhostSaved, GhostUpload,
    HabitantsPolicy, HallView, NetworkGameInfo, NetworkPlace, NetworkProfile,
    PartyPresenceResponse, RealmAddress, RealmConfig, RealmKind, ResultsRequest, ResultsResponse,
};
use shared::messages::{PlayerId, ServerToClientMessage};
use shared::players::game_mode::GameMode;
use shared::world::liquid::Liquid;
use shared::world::{well_surface, BlockHitbox, Chunk, WorldGenSettings, WorldPreset};
use shared::{GameFolderPaths, GameServerConfig, ModSource, NewWorldSettings, CHUNK_SIZE};
use uuid::Uuid;

use crate::hub::{RealmLink, RealmWatch};
use crate::init::{init_with_options, ServerLobby, ServerOptions};
use crate::mods::Mods;
use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;
use crate::world::generation::{standing_on, WorldGenerator};
use crate::world::simulation::LoadedGenerator;

/// The start of the host of the places the bench hub gives, which no server has: `lobby` after
/// it for the way back, a game's id for another game. The client knows it too
/// (`client::bench::BENCH_HOST_PREFIX`).
pub const BENCH_HOST_PREFIX: &str = "bench-";

/// The folder of the game folder that holds what the bench keeps: the ghosts of its runs.
pub const BENCH_DIR: &str = "bench";

/// The world of a game of the bench, never saved.
pub const BENCH_WORLD: &str = "bench";

/// The account of the hub a player of the bench is, from its name: always the same for a name,
/// so that its ghosts and records follow it from one session to the next.
pub fn bench_account(name: &str) -> Uuid {
    let name = name.to_lowercase();
    let hash = |seed: u64| {
        name.bytes().fold(seed, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        })
    };
    Uuid::from_u128(
        (u128::from(hash(0xcbf2_9ce4_8422_2325)) << 64) | u128::from(hash(0x6c62_272e_07bb_0142)),
    )
}

/// The coins of one player of a round, as the hub's catalogue counts them
/// (`hub/network.example.toml`, `[games.rewards]`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rewards {
    pub participation: u32,
    pub win: u32,
    pub finish: u32,
    pub best_time: u32,
    pub score: u32,
    pub score_cap: u32,
}

/// A game of the catalogue of the bench.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenchGame {
    pub id: String,
    pub name: String,
    pub min_players: u32,
    pub max_players: u32,
    pub rewards: Rewards,
}

/// The games of the hub's catalogue file, `hub/network.example.toml`: the few keys the bench
/// needs, read line by line (the server has no TOML reader). A game it does not list is played
/// all the same, with `participation` 2 and `win` 10.
pub fn read_catalogue(text: &str) -> Vec<BenchGame> {
    let mut games: Vec<BenchGame> = Vec::new();
    for line in text.lines().map(str::trim) {
        if line == "[[games]]" {
            games.push(BenchGame {
                id: String::new(),
                name: String::new(),
                min_players: 1,
                max_players: 16,
                rewards: Rewards::default(),
            });
            continue;
        }
        if line.starts_with('[') {
            // a table of something else (the seasons): no more games
            if !line.starts_with("[games") {
                break;
            }
            continue;
        }
        let (Some(game), Some((key, value))) = (games.last_mut(), line.split_once('=')) else {
            continue;
        };
        let value = value.trim();
        let number = || value.parse::<u32>().ok();
        match key.trim() {
            "id" => game.id = value.trim_matches('"').to_string(),
            "name" => game.name = value.trim_matches('"').to_string(),
            "min_players" => game.min_players = number().unwrap_or(1),
            "max_players" => game.max_players = number().unwrap_or(16),
            "rewards" => {
                let inner = value.trim_start_matches('{').trim_end_matches('}');
                for pair in inner.split(',') {
                    let Some((name, amount)) = pair.split_once('=') else {
                        continue;
                    };
                    let amount = amount.trim().parse().unwrap_or(0);
                    match name.trim() {
                        "participation" => game.rewards.participation = amount,
                        "win" => game.rewards.win = amount,
                        "finish" => game.rewards.finish = amount,
                        "best_time" => game.rewards.best_time = amount,
                        "score" => game.rewards.score = amount,
                        "score_cap" => game.rewards.score_cap = amount,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    games.retain(|game| !game.id.is_empty());
    games
}

/// The catalogue file of the repository whose data folder is `assets`: `hub/network.example.toml`
/// beside `data/`. Empty when there is none, as in a release folder.
pub fn catalogue_beside(assets: &Path) -> Vec<BenchGame> {
    let file = assets.join("../hub/network.example.toml");
    std::fs::read_to_string(file)
        .map(|text| read_catalogue(&text))
        .unwrap_or_default()
}

/// The coins of each player of `results`, by the `rewards` of the game.
pub fn credits(results: &[GameResult], rewards: &Rewards) -> Vec<Credit> {
    let best_time = results.iter().filter_map(|result| result.time_ms).min();
    results
        .iter()
        .map(|result| {
            let mut coins = rewards.participation;
            if result.won {
                coins += rewards.win;
            }
            if result.time_ms.is_some() {
                coins += rewards.finish;
            }
            if result.time_ms.is_some() && result.time_ms == best_time {
                coins += rewards.best_time;
            }
            if result.score > 0 && rewards.score > 0 {
                let points = u32::try_from(result.score).unwrap_or(u32::MAX);
                let points = if rewards.score_cap > 0 {
                    points.min(rewards.score_cap)
                } else {
                    points
                };
                coins = coins.saturating_add(points.saturating_mul(rewards.score));
            }
            Credit {
                account: result.account,
                coins,
                progress: None,
            }
        })
        .collect()
}

/// What the bench hub keeps.
struct HubState {
    /// The game the bench plays.
    game: String,
    catalogue: Vec<BenchGame>,
    /// What each account won since the bench started.
    profiles: HashMap<Uuid, NetworkProfile>,
    /// The folder of the ghosts of this game: `<course>/<account>.json`.
    ghosts: PathBuf,
}

impl HubState {
    fn rewards(&self) -> Rewards {
        self.catalogue
            .iter()
            .find(|game| game.id == self.game)
            .map(|game| game.rewards.clone())
            .unwrap_or(Rewards {
                participation: 2,
                win: 10,
                ..Rewards::default()
            })
    }

    fn games(&self) -> Vec<NetworkGameInfo> {
        let mut games: Vec<NetworkGameInfo> = self
            .catalogue
            .iter()
            .map(|game| NetworkGameInfo {
                id: game.id.clone(),
                name: game.name.clone(),
                min_players: game.min_players,
                max_players: game.max_players,
                players: 0,
                instances: 0,
                rounds_week: 0,
            })
            .collect();
        if !games.iter().any(|game| game.id == self.game) {
            games.push(NetworkGameInfo {
                id: self.game.clone(),
                name: self.game.clone(),
                min_players: 1,
                max_players: 16,
                players: 0,
                instances: 1,
                rounds_week: 0,
            });
        }
        games
    }

    /// Credits the players of a round, and keeps it in their profiles.
    fn take_results(&mut self, request: &ResultsRequest) -> Vec<Credit> {
        let credited = credits(&request.results, &self.rewards());
        for (result, credit) in request.results.iter().zip(&credited) {
            let profile = self.profiles.entry(result.account).or_default();
            profile.coins += u64::from(credit.coins);
            profile.played += 1;
            profile.wins += u32::from(result.won);
            let stats = match profile
                .games
                .iter()
                .position(|stats| stats.game == self.game)
            {
                Some(at) => &mut profile.games[at],
                None => {
                    profile.games.push(GameStats {
                        game: self.game.clone(),
                        played: 0,
                        wins: 0,
                        best_score: None,
                        best_time_ms: None,
                    });
                    profile.games.last_mut().expect("just pushed")
                }
            };
            stats.played += 1;
            stats.wins += u32::from(result.won);
            stats.best_score = stats.best_score.max(Some(result.score));
            stats.best_time_ms = match (stats.best_time_ms, result.time_ms) {
                (Some(best), Some(time)) => Some(best.min(time)),
                (best, time) => best.or(time),
            };
            info!(
                "Bench hub: {} placed {}{}, +{} shards (not kept by the network)",
                result.account,
                result.placement,
                if result.won { ", won" } else { "" },
                credit.coins
            );
        }
        credited
    }

    fn ghost_file(&self, course: &str, account: Uuid) -> PathBuf {
        self.ghosts.join(course).join(format!("{account}.json"))
    }

    fn read_ghost(path: &Path) -> Option<GhostRun> {
        serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
    }

    /// The best run of all on `course`.
    fn record(&self, course: &str) -> Option<GhostRun> {
        std::fs::read_dir(self.ghosts.join(course))
            .ok()?
            .filter_map(|entry| Self::read_ghost(&entry.ok()?.path()))
            .min_by_key(|run| run.time_ms)
    }

    fn save_ghost(&self, course: &str, account: Uuid, upload: GhostUpload) -> GhostSaved {
        let file = self.ghost_file(course, account);
        let best = Self::read_ghost(&file).is_none_or(|run| upload.time_ms < run.time_ms);
        let record = self
            .record(course)
            .is_none_or(|run| upload.time_ms < run.time_ms);
        if best {
            let run = GhostRun {
                account,
                name: String::new(),
                time_ms: upload.time_ms,
                data: upload.data,
            };
            let written = std::fs::create_dir_all(file.parent().expect("a course folder"))
                .and_then(|()| {
                    std::fs::write(&file, serde_json::to_string(&run).unwrap_or_default())
                });
            if let Err(err) = written {
                warn!(
                    "Bench hub: could not keep the ghost in {}: {err}",
                    file.display()
                );
            }
        }
        GhostSaved { best, record }
    }

    /// The answer to a request: its status and its JSON body.
    fn answer(&mut self, method: &str, path: &str, body: &str) -> (u16, String) {
        let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        match (method, segments.as_slice()) {
            ("PUT", ["v1", "network", "phase"]) => {
                info!("Bench hub: phase {body}");
                (200, "{}".to_string())
            }
            ("POST", ["v1", "network", "results"]) => match serde_json::from_str(body) {
                Ok(request) => json(&ResultsResponse {
                    credited: self.take_results(&request),
                }),
                Err(err) => bad_request(&err.to_string()),
            },
            ("POST", ["v1", "network", "lobby"]) => json(&place("lobby")),
            ("POST", ["v1", "network", "queue"]) => {
                #[derive(serde::Deserialize)]
                struct Queue {
                    game: String,
                }
                match serde_json::from_str::<Queue>(body) {
                    Ok(queue) => json(&place(&queue.game)),
                    Err(err) => bad_request(&err.to_string()),
                }
            }
            ("GET", ["v1", "network", "profiles", account]) => {
                let profile = account
                    .parse::<Uuid>()
                    .ok()
                    .and_then(|account| self.profiles.get(&account).cloned())
                    .unwrap_or_default();
                json(&profile)
            }
            ("GET", ["v1", "network", "games"]) => json(&self.games()),
            ("PUT", ["v1", "network", "parties"]) => json(&PartyPresenceResponse::default()),
            // the habitants of the bench: the default policy, none excluded
            ("PUT", ["v1", "network", "habitants"]) => json(&HabitantsPolicy::default()),
            // the bench has no accounts to crown: the lobby's Hall stands empty
            ("GET", ["v1", "network", "hall"]) => json(&HallView::default()),
            ("PUT", ["v1", "network", "ghosts", course, account]) => {
                let (Ok(account), true) = (account.parse::<Uuid>(), is_course_id(course)) else {
                    return bad_request("not a course and an account");
                };
                match serde_json::from_str::<GhostUpload>(body) {
                    Ok(upload) => json(&self.save_ghost(course, account, upload)),
                    Err(err) => bad_request(&err.to_string()),
                }
            }
            ("GET", ["v1", "network", "ghosts", course, whose]) if is_course_id(course) => {
                let run = match *whose {
                    "record" => self.record(course),
                    account => account
                        .parse::<Uuid>()
                        .ok()
                        .and_then(|account| Self::read_ghost(&self.ghost_file(course, account))),
                };
                match run {
                    Some(run) => json(&run),
                    None => (404, error_json("not_found", "no run on this course")),
                }
            }
            ("PUT", ["v1", "realms", _, "players"])
            | ("POST", ["v1", "network", "warnings", "delivered"]) => (200, "{}".to_string()),
            _ => (
                404,
                error_json("not_found", "the bench hub does not answer this"),
            ),
        }
    }
}

/// A good answer, `value` in JSON.
fn json<T: serde::Serialize>(value: &T) -> (u16, String) {
    (200, serde_json::to_string(value).unwrap_or_default())
}

/// The place of the bench for a player going to `game`, or back with `lobby`.
fn place(game: &str) -> NetworkPlace {
    NetworkPlace::Address(RealmAddress {
        host: format!("{BENCH_HOST_PREFIX}{game}"),
        port: 0,
        connect_token: None,
    })
}

fn error_json(code: &str, message: &str) -> String {
    serde_json::json!({ "error": code, "message": message }).to_string()
}

fn bad_request(message: &str) -> (u16, String) {
    (400, error_json("bad_request", message))
}

/// The hub of the bench, on a port of the loopback, until it is dropped.
pub struct BenchHub {
    url: String,
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl BenchHub {
    /// Starts the hub of the bench for `game`, with the games of `catalogue`, keeping the
    /// ghosts in `ghosts`.
    pub fn start(game: &str, catalogue: Vec<BenchGame>, ghosts: PathBuf) -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let state = Arc::new(Mutex::new(HubState {
            game: game.to_string(),
            catalogue,
            profiles: HashMap::new(),
            ghosts,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::Builder::new()
            .name("bench hub".to_string())
            .spawn(move || {
                for stream in listener.incoming() {
                    if stopped.load(Ordering::Relaxed) {
                        return;
                    }
                    let Ok(stream) = stream else { continue };
                    let state = state.clone();
                    // a call blocks its caller's thread only: answer each in its own
                    std::thread::spawn(move || serve(stream, &state));
                }
            })?;
        Ok(Self {
            url: format!("http://{address}"),
            address,
            stop,
            thread: Some(thread),
        })
    }

    pub fn url(&self) -> &str {
        &self.url
    }
}

impl Drop for BenchHub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // wakes the listener, which sees the stop
        let _ = TcpStream::connect(self.address);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Reads one request of `stream` and writes its answer.
fn serve(mut stream: TcpStream, state: &Mutex<HubState>) {
    let Ok(clone) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(clone);
    let mut first = String::new();
    if reader.read_line(&mut first).unwrap_or(0) == 0 {
        return;
    }
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
            break;
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0; length.min(1 << 20)];
    if reader.read_exact(&mut body).is_err() {
        return;
    }
    let body = String::from_utf8_lossy(&body);
    let mut words = first.split_whitespace();
    let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    let path = path.split('?').next().unwrap_or(path);
    let (status, answer) = state
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .answer(method, path, &body);
    let response = format!(
        "HTTP/1.1 {status} {}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
        if status == 200 { "OK" } else { "Error" },
        answer.len()
    );
    let _ = stream.write_all(response.as_bytes());
}

/// The network pack of the lobby, which the bench runs as the network's lobby rather than a game.
pub const BENCH_LOBBY_PACK: &str = "lobby";

/// The realm of an instance of `game` linked to the bench hub at `url`, or of the lobby for
/// [`BENCH_LOBBY_PACK`]: public, as the network's, so with no whitelist; nothing it says changes
/// later.
pub fn bench_realm(url: &str, game: &str) -> RealmWatch {
    // nothing is ever sent: the realm keeps its first config
    let (_, receiver) = mpsc::channel();
    RealmWatch {
        initial: RealmConfig {
            public: true,
            kind: if game == BENCH_LOBBY_PACK {
                RealmKind::Lobby
            } else {
                RealmKind::Game
            },
            game: (game != BENCH_LOBBY_PACK).then(|| game.to_string()),
            ..RealmConfig::default()
        },
        events: receiver,
        link: RealmLink::new(url, Uuid::nil(), "bench".to_string()),
    }
}

/// The world of the bench: void, without the engine's villages and dungeons, as the realm agent
/// makes one for an instance (`--world-type void`).
pub fn bench_world() -> NewWorldSettings {
    NewWorldSettings {
        generation: Some(WorldGenSettings {
            preset: WorldPreset::Void,
            villages: false,
            dungeons: false,
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Runs a server of the bench on `socket` for the network pack `game` until it stops: `config`
/// with the bench's world, and a bench hub for the time it runs; or, for a world of a content
/// pack ([`BENCH_WORLD_PREFIX`]), that world (`run_pack_world`). The solo server of the game runs
/// it in place of `crate::init` (`client::local_server`).
pub fn run(
    socket: UdpSocket,
    config: GameServerConfig,
    paths: GameFolderPaths,
    game: &str,
) -> Result<(), String> {
    match game.strip_prefix(BENCH_WORLD_PREFIX) {
        Some(pack) => run_pack_world(socket, config, paths, pack),
        None => run_with_status(socket, None, config, paths, game),
    }
}

/// The start of the id of a world of the bench, before the name of a pack of the content
/// (`world:abyss`). The client knows it too (`client::bench::BENCH_WORLD_PREFIX`).
pub const BENCH_WORLD_PREFIX: &str = "world:";

/// The world of a content pack on the bench, of `seed` (a random one without): made as a new
/// world is by default, its players in Creative.
pub fn bench_pack_world(seed: Option<u32>) -> NewWorldSettings {
    NewWorldSettings {
        seed,
        game_mode: Some(GameMode::Creative),
        ..Default::default()
    }
}

/// Runs a new world of the bench for the content pack `pack` on `socket` until it stops: never
/// saved, of the seed of `config` if it has one (the tests), with the mods of the packs of the
/// content, its players spawning at the rim of the place `pack` of its mod (`spawn_at_rim`).
fn run_pack_world(
    socket: UdpSocket,
    mut config: GameServerConfig,
    paths: GameFolderPaths,
    pack: &str,
) -> Result<(), String> {
    info!("The bench opens a new world of the pack {pack}");
    config.world_name = BENCH_WORLD.to_string();
    config.new_world = bench_pack_world(config.new_world.seed);
    config.mods = ModSource::Packs;
    let options = ServerOptions {
        ephemeral: true,
        spawn_at_rim: Some(pack.to_string()),
        ..ServerOptions::default()
    };
    init_with_options(socket, None, config, paths, None, options)
}

/// In how many directions around its centre the rim of a well is looked for.
const RIM_DIRECTIONS: usize = 32;
/// How far from its centre the rim of a well is looked for, in blocks.
const RIM_REACH: i32 = 640;
/// How many columns in a row past the well's lowered ones make its rim: more than a cell of the
/// wells (`SKY_WELL_STEP`), so that a column of a needle or a ledge left at the engine's height
/// in the well is not taken for it.
const RIM_RUN: i32 = 20;
/// How far past the edge of the well a player stands at least, in blocks: the wells are sampled
/// every `SKY_WELL_STEP` blocks, so the edge is known within that.
const RIM_BACK: i32 = 4;
/// How many columns further out, one after the other, are tried for one to stand on.
const RIM_TRIES: i32 = 12;
/// How far down a player at the rim looks, in radians: the shaft fills the view.
const RIM_PITCH: f32 = 0.35;

/// The column a player stands on at the rim of a well around `centre`, and the height of the
/// ground there: in the direction of the nearest rim (a spur, rather than a bay or a gorge going
/// out of it), the first column from `RIM_BACK` blocks past its edge where `ground` (the height
/// of the block a player stands on, none for no firm ground) finds firm ground, else in the
/// direction of the next nearest. A column is in the well where `lowered`. None without a well
/// around `centre`, or no ground at its rim.
pub fn rim_stand(
    centre: IVec2,
    lowered: impl Fn(i32, i32) -> bool,
    mut ground: impl FnMut(i32, i32) -> Option<i32>,
) -> Option<IVec3> {
    let column = |angle: f32, r: i32| {
        let r = r as f32;
        centre
            + IVec2::new(
                (r * angle.cos()).round() as i32,
                (r * angle.sin()).round() as i32,
            )
    };
    let mut edges: Vec<(i32, f32)> = (0..RIM_DIRECTIONS)
        .filter_map(|i| {
            let angle = i as f32 * std::f32::consts::TAU / RIM_DIRECTIONS as f32;
            let (mut entered, mut run) = (false, 0);
            for r in 0..RIM_REACH {
                let at = column(angle, r);
                if lowered(at.x, at.y) {
                    (entered, run) = (true, 0);
                } else if entered {
                    run += 1;
                    if run == RIM_RUN {
                        return Some((r + 1 - RIM_RUN, angle));
                    }
                }
            }
            None
        })
        .collect();
    edges.sort_by_key(|&(edge, _)| edge);
    edges.into_iter().find_map(|(edge, angle)| {
        (edge + RIM_BACK..edge + RIM_BACK + RIM_TRIES).find_map(|r| {
            let at = column(angle, r);
            ground(at.x, at.y).map(|height| IVec3::new(at.x, height, at.y))
        })
    })
}

/// The look, yaw and pitch as the client's camera counts them (`ModLook`), of a player at
/// `from` turned to the column `to`, a little down.
pub fn look_to(from: IVec2, to: IVec2) -> (f32, f32) {
    let ahead = (to - from).as_vec2();
    ((-ahead.x).atan2(-ahead.y), RIM_PITCH)
}

/// The height of the block a player stands on in the column `(x, z)` of the world `generator`
/// makes, with its chunks: the highest block that stops a player there, if it is the ground,
/// within a block of the engine's surface (not a tree's crown or a block a mod put over it),
/// and no liquid. The chunks it generates are kept in `chunks`.
fn firm_ground(
    generator: &WorldGenerator,
    chunks: &mut std::collections::HashMap<IVec3, Chunk>,
    x: i32,
    z: i32,
) -> Option<i32> {
    let surface = generator.terrain().column_shape(x, z).height;
    for y in (surface - 2..=surface + 40).rev() {
        let at = IVec3::new(x, y, z);
        let chunk_pos = at.div_euclid(IVec3::splat(CHUNK_SIZE));
        let chunk = chunks
            .entry(chunk_pos)
            .or_insert_with(|| generator.generate_chunk(chunk_pos));
        let Some(block) = chunk.get(at.rem_euclid(IVec3::splat(CHUNK_SIZE))) else {
            continue;
        };
        if Liquid::of(block.id).is_some() {
            return None;
        }
        if !matches!(block.id.get_hitbox(), BlockHitbox::None) {
            return ((y - surface).abs() <= 1).then_some(y);
        }
    }
    None
}

/// The look a new player of the world is turned to once it plays (`turn_to_rim`), and those
/// turned already.
#[derive(Resource)]
pub struct RimLook {
    yaw: f32,
    pitch: f32,
    turned: std::collections::HashSet<PlayerId>,
}

/// Moves the spawn of the world of `app` to the rim of the well around the place `place` of its
/// mods (`rim_stand`), and has its players turned to the well. The spawn stays where it was,
/// with a warning, without that place or a well around it.
pub fn spawn_at_rim(app: &mut App, place: &str) {
    let world = app.world_mut();
    let generator = world.resource::<LoadedGenerator>().0.clone();
    let found = world.resource_scope(|world, mut mods: bevy::prelude::Mut<Mods>| {
        let mut world_map = world.resource_mut::<ServerWorldMap>();
        let from = world_map.spawn.floor().as_ivec3();
        let centre = mods.locate(place, from, &mut world_map).flatten()?.xz();
        let wells = mods.sky_wells();
        let mut chunks = std::collections::HashMap::new();
        let stand = rim_stand(
            centre,
            |x, z| well_surface(&wells, x, z).is_some(),
            |x, z| firm_ground(&generator, &mut chunks, x, z),
        )?;
        Some((stand, centre))
    });
    let Some((stand, centre)) = found else {
        warn!("No rim of a well around /locate {place}: the players spawn where they would");
        return;
    };
    info!("The players spawn at the rim of {place}, at {stand}, its centre at {centre}");
    let (yaw, pitch) = look_to(stand.xz(), centre);
    world.resource_mut::<ServerWorldMap>().spawn = standing_on(stand.x, stand.y, stand.z);
    world.insert_resource(RimLook {
        yaw,
        pitch,
        turned: Default::default(),
    });
    app.add_systems(Update, turn_to_rim);
}

/// Turns each player to the well once it plays: at its first input, after the client placed its
/// camera from the player's spawn.
fn turn_to_rim(
    mut look: ResMut<RimLook>,
    lobby: Res<ServerLobby>,
    mut world_map: ResMut<ServerWorldMap>,
    mut server: ResMut<RenetServer>,
) {
    let (yaw, pitch) = (look.yaw, look.pitch);
    for (&id, player) in world_map.players.iter_mut() {
        if player.last_input_processed == 0
            || !lobby.players.contains_key(&id)
            || !look.turned.insert(id)
        {
            continue;
        }
        // as `players.teleport-facing` turns a player: the yaw around y, then the pitch
        player.camera_transform = Transform::from_rotation(
            bevy::math::Quat::from_rotation_y(yaw) * bevy::math::Quat::from_rotation_x(-pitch),
        );
        server.send_game_message(id, ServerToClientMessage::ModLook { yaw, pitch });
    }
}

/// `run`, answering the status requests on `status`: the dedicated server's `--bench`.
pub fn run_with_status(
    socket: UdpSocket,
    status: Option<UdpSocket>,
    mut config: GameServerConfig,
    paths: GameFolderPaths,
    game: &str,
) -> Result<(), String> {
    let network_packs = ServerOptions::network_packs(&paths, &[game.to_string()])?;
    let hub = BenchHub::start(
        game,
        catalogue_beside(&paths.assets_folder_path),
        paths
            .game_folder_path
            .join(BENCH_DIR)
            .join("ghosts")
            .join(game),
    )
    .map_err(|err| format!("Could not start the hub of the bench: {err}"))?;
    info!("The bench plays {game}, its hub at {}", hub.url());
    warm_the_other_games(&paths, game);
    config.world_name = BENCH_WORLD.to_string();
    config.new_world = bench_world();
    // the mods of the content's packs (the Abyss's) have nothing to do on the void world of a
    // game, and cost a second of their worldgen's start at each game opened
    config.mods = ModSource::Off;
    let realm = bench_realm(hub.url(), game);
    let options = ServerOptions {
        network_packs,
        ephemeral: true,
        bench: true,
        habitants: true,
        ..ServerOptions::default()
    };
    let result = init_with_options(socket, status, config, paths, Some(realm), options);
    drop(hub);
    result
}

/// Has the mods of every game of the bench but `game` compiled into the cache, on a thread of its
/// own, from the last built: a game opened next (a portal of the lobby, a mod saved meanwhile)
/// then loads them at once instead of compiling them, half a second each.
fn warm_the_other_games(paths: &GameFolderPaths, game: &str) {
    let Some(folder) = crate::init::network_folder(paths) else {
        return;
    };
    let files: Vec<PathBuf> = bench_games(paths)
        .into_iter()
        .filter(|(other, built)| other != game && *built)
        .flat_map(|(other, _)| {
            let dir = folder.join(other);
            [dir.join("gameplay.wasm"), dir.join("worldgen.wasm")]
        })
        .filter(|file| file.is_file())
        .collect();
    let spawned = std::thread::Builder::new()
        .name("bench warm".to_string())
        .spawn(move || crate::mods::warm_compiled(&files));
    if let Err(err) = spawned {
        warn!("Could not compile the other games of the bench ahead: {err}");
    }
}

/// The games of the bench: the network packs of the data folder of `paths` with their sources
/// (`mod/Cargo.toml`, as the client's bench lists them), by id, each with whether its
/// `gameplay.wasm` is built.
pub fn bench_games(paths: &GameFolderPaths) -> BTreeMap<String, bool> {
    let Some(folder) = crate::init::network_folder(paths) else {
        return BTreeMap::new();
    };
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let name = path.file_name()?.to_str()?.to_string();
            path.join("mod/Cargo.toml")
                .is_file()
                .then(|| (name, path.join("gameplay.wasm").is_file()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(placement: u32, won: bool, time_ms: Option<u64>, score: i64) -> GameResult {
        GameResult {
            account: bench_account(&format!("p{placement}")),
            placement,
            won,
            score,
            time_ms,
            ..serde_json::from_str(
                r#"{"account":"00000000-0000-0000-0000-000000000000","placement":1,"won":false}"#,
            )
            .unwrap()
        }
    }

    /// A well of radius 100 around (1000, -400), with a bay going 30 further out in the
    /// directions of positive x, and a tree over the first column past its edge at negative z.
    #[test]
    fn a_player_stands_on_the_ground_at_the_nearest_rim_of_a_well() {
        let centre = IVec2::new(1000, -400);
        let lowered = |x: i32, z: i32| {
            let at = IVec2::new(x, z) - centre;
            let radius = if at.x > 0 { 130.0 } else { 100.0 };
            at.as_vec2().length() < radius
        };
        let mut asked = 0;
        let stand = rim_stand(centre, lowered, |x, z| {
            asked += 1;
            // a crown over the nearest columns past the edge at negative z
            let crown = x == centre.x && (-100 - RIM_BACK - 1..-100).contains(&(z - centre.y));
            (!crown).then_some(70)
        })
        .unwrap();
        assert_eq!(stand.y, 70);
        let from_centre = (stand.xz() - centre).as_vec2();
        assert!(!lowered(stand.x, stand.z), "{stand}");
        // past the edge, on the side of no bay
        assert!(from_centre.x <= 0.0, "{stand}");
        let out = from_centre.length();
        assert!(
            (100.0 + RIM_BACK as f32 - 1.0..=100.0 + (RIM_BACK + RIM_TRIES) as f32).contains(&out)
        );
        assert!(asked < 10, "{asked} columns asked");
        // no well, or no ground around it
        assert_eq!(rim_stand(centre, |_, _| false, |_, _| Some(70)), None);
        assert_eq!(rim_stand(centre, lowered, |_, _| None), None);
    }

    #[test]
    fn a_player_at_the_rim_looks_down_to_the_centre() {
        let (yaw, pitch) = look_to(IVec2::new(0, 0), IVec2::new(0, -50));
        assert!(yaw.abs() < 1e-6 && pitch > 0.0);
        // yaw grows toward the left: -x is a quarter turn from -z
        let (yaw, _) = look_to(IVec2::new(10, 10), IVec2::new(-90, 10));
        assert!((yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-6, "{yaw}");
    }

    #[test]
    fn an_account_of_the_bench_follows_the_name_whatever_its_case() {
        assert_eq!(bench_account("PlayerOne"), bench_account("playerone"));
        assert_ne!(bench_account("PlayerOne"), bench_account("PlayerTwo"));
    }

    #[test]
    fn the_catalogue_of_the_hub_is_read() {
        let games = read_catalogue(
            r#"
# a comment
[[games]]
id = "floor"
name = "Collapse"
min_players = 2
max_players = 12
rewards = { participation = 2, win = 10 }

[[games]]
id = "course"
name = "The Maze"
min_players = 1
max_players = 16
rewards = { participation = 2, finish = 5, best_time = 10 }

[[seasons]]
number = 1
"#,
        );
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].id, "floor");
        assert_eq!(games[0].min_players, 2);
        assert_eq!(games[0].rewards.win, 10);
        assert_eq!(games[1].rewards.best_time, 10);
    }

    #[test]
    fn the_repository_catalogue_lists_the_games() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data");
        let games = catalogue_beside(&assets);
        assert!(games.iter().any(|game| game.id == "replica"));
    }

    #[test]
    fn the_coins_add_up_as_the_hub_counts_them() {
        let rewards = Rewards {
            participation: 2,
            win: 10,
            finish: 5,
            best_time: 10,
            score: 1,
            score_cap: 3,
        };
        let results = [
            result(1, true, Some(30_000), 7),
            result(2, false, Some(40_000), 0),
            result(3, false, None, 0),
        ];
        let coins: Vec<u32> = credits(&results, &rewards)
            .iter()
            .map(|credit| credit.coins)
            .collect();
        assert_eq!(coins, [2 + 10 + 5 + 10 + 3, 2 + 5, 2]);
    }

    #[test]
    fn the_bench_hub_answers_the_routes_of_an_instance() {
        let ghosts = tempfile::tempdir().unwrap();
        let mut hub = HubState {
            game: "course".into(),
            catalogue: Vec::new(),
            profiles: HashMap::new(),
            ghosts: ghosts.path().to_path_buf(),
        };
        assert_eq!(hub.answer("PUT", "/v1/network/phase", "{}").0, 200);
        let (status, body) = hub.answer("POST", "/v1/network/lobby", "{}");
        assert_eq!(status, 200);
        assert!(body.contains("bench-lobby"), "{body}");
        let (_, body) = hub.answer("POST", "/v1/network/queue", r#"{"game":"wall"}"#);
        assert!(body.contains("bench-wall"), "{body}");

        let account = bench_account("PlayerOne");
        let results = ResultsRequest {
            results: vec![GameResult {
                account,
                ..result(1, true, None, 0)
            }],
            round: 0,
        };
        let (status, body) = hub.answer(
            "POST",
            "/v1/network/results",
            &serde_json::to_string(&results).unwrap(),
        );
        assert_eq!(status, 200);
        let credited: ResultsResponse = serde_json::from_str(&body).unwrap();
        assert_eq!(credited.credited[0].coins, 12);
        let (_, body) = hub.answer("GET", &format!("/v1/network/profiles/{account}"), "");
        let profile: NetworkProfile = serde_json::from_str(&body).unwrap();
        assert_eq!((profile.coins, profile.played, profile.wins), (12, 1, 1));

        let route = format!("/v1/network/ghosts/maze.1/{account}");
        assert_eq!(hub.answer("GET", &route, "").0, 404);
        let upload =
            |time_ms| serde_json::json!({ "time_ms": time_ms, "data": "AAAA" }).to_string();
        let (_, body) = hub.answer("PUT", &route, &upload(41_000));
        assert_eq!(body, r#"{"best":true,"record":true}"#);
        let (_, body) = hub.answer("PUT", &route, &upload(50_000));
        assert_eq!(body, r#"{"best":false,"record":false}"#);
        let (status, body) = hub.answer("GET", "/v1/network/ghosts/maze.1/record", "");
        assert_eq!(status, 200);
        let run: GhostRun = serde_json::from_str(&body).unwrap();
        assert_eq!(run.time_ms, 41_000);
        assert_eq!(hub.answer("GET", "/v1/network/hall", "").0, 200);
        assert_eq!(hub.answer("GET", "/v1/network/nothing", "").0, 404);
    }

    #[test]
    fn the_bench_hub_answers_over_http() {
        let ghosts = tempfile::tempdir().unwrap();
        let hub = BenchHub::start("replica", Vec::new(), ghosts.path().to_path_buf()).unwrap();
        let link = RealmLink::new(hub.url(), Uuid::nil(), "bench".into());
        let phase = rustcraft_protocol::api::PhaseRequest {
            phase: rustcraft_protocol::api::NetworkPhase::Waiting,
            players: 1,
            max_players: Some(4),
        };
        crate::hub::send_phase(&link, &phase).unwrap();
        let games = crate::hub::network_games(&link).unwrap();
        assert!(games.iter().any(|game| game.id == "replica"));
        drop(hub);
    }
}
