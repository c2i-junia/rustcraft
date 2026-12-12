use std::net::{IpAddr, Ipv4Addr};
use std::process::ExitCode;

use bevy::log::tracing_subscriber::filter::filter_fn;
use bevy::log::tracing_subscriber::layer::SubscriberExt;
use bevy::log::tracing_subscriber::util::SubscriberInitExt;
use bevy::log::{error, info, tracing_subscriber::EnvFilter, warn};
use clap::builder::{PossibleValuesParser, TypedValueParser};
use clap::Parser;
use rustcraft_protocol::{check_hub_url, normalize_address, DEFAULT_HUB};
use server::acquire_socket_by_port;
use server::hub::{watch_realm, RealmLink, REALM_EVERY};
use shared::players::game_mode::GameMode;
use shared::status::status_port;
use shared::world::hostiles::Difficulty;
use shared::world::{WorldGenSettings, WorldPreset};
use shared::{
    get_game_folder_paths, GameServerConfig, NewWorldSettings, ServerAuth,
    DEFAULT_MAX_RENDER_DISTANCE, DEFAULT_PORT, MAX_PLAYERS,
};
use uuid::Uuid;

/// The environment variable that holds the token of a hosted world: not a flag, which `ps` shows.
const REALM_TOKEN_VARIABLE: &str = "RUSTCRAFT_REALM_TOKEN";

/// The exit code of a process interrupted twice: 128 + SIGINT.
const INTERRUPTED_EXIT_CODE: i32 = 130;

/// The world types a flag takes: the names of the game, in kebab-case.
fn world_types() -> PossibleValuesParser {
    // Leaked once, as the parser keeps its names for the life of the process
    PossibleValuesParser::new(
        WorldPreset::NAMES.map(|name| &*Box::leak(name.replace('_', "-").into_boxed_str())),
    )
}

fn game_modes() -> impl clap::builder::TypedValueParser<Value = GameMode> {
    PossibleValuesParser::new(GameMode::WORLD_DEFAULTS.map(GameMode::name))
        .map(|name| GameMode::from_name(&name).expect("a name of the game"))
}

fn difficulties() -> impl clap::builder::TypedValueParser<Value = Difficulty> {
    PossibleValuesParser::new(Difficulty::ALL.map(Difficulty::name))
        .map(|name| Difficulty::from_name(&name).expect("a name of the game"))
}

/// How the server knows who its players are.
#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
enum AuthFlag {
    /// A player is who it says it is
    Offline,
    /// A player needs an account of the hub of `--hub`
    Hub,
}

#[derive(Parser, Debug)]
#[command(version = build_version(), about, long_about = None)]
struct Args {
    /// The UDP port of the game; the server also answers the status requests of the server list
    /// on the port after it
    #[arg(short, long, default_value_t = DEFAULT_PORT)]
    port: u16,

    /// The world to load from `saves/<name>` of the game folder, created when it does not exist
    /// yet
    #[arg(short, long, default_value = "default")]
    world: String,

    /// The game folder to use instead of the default one
    #[arg(short, long)]
    game_folder_path: Option<String>,

    /// The data folder, whose `content/rustcraft/*.ron`, then `content/<pack>/*.ron`, define the
    /// properties of the blocks and items, read again once saved
    #[arg(long)]
    assets_folder_path: Option<String>,

    /// Reads the content files, prints what is wrong in them (the file, the key and the reason)
    /// or what may be a typo in them, and exits: no world, no network. 0 when they are valid.
    /// Takes the folder of the `*.ron` files, checked alone; by default, those the server reads:
    /// the base game's and those of every pack beside it, whose built mods are also loaded and
    /// their `init` run
    #[arg(long, value_name = "DIR", num_args = 0..=1, default_missing_value = "")]
    check_content: Option<String>,

    /// Compiles the mods of every pack of the data folder, of the content and of the official
    /// network, into the cache of compiled mods (`$XDG_CACHE_HOME/rustcraft/wasm`), and exits:
    /// the server image does it once, so that its worlds load their mods at once
    #[arg(long, conflicts_with = "check_content")]
    precompile_mods: bool,

    /// With `--check-content`: lists every note, not only how many there are
    #[arg(long, requires = "check_content")]
    verbose: bool,

    /// The largest render distance a player may ask for, in chunks
    #[arg(long, default_value_t = DEFAULT_MAX_RENDER_DISTANCE)]
    max_render_distance: u32,

    /// Makes this player an operator before the server starts, in `ops.ron` of the game
    /// folder: how a server gets its first operator. May be given several times
    #[arg(long = "op", value_name = "NAME")]
    ops: Vec<String>,

    /// The most players connected at once
    #[arg(
        long,
        default_value_t = MAX_PLAYERS as u32,
        value_parser = clap::value_parser!(u32).range(1..=MAX_PLAYERS as i64),
    )]
    max_players: u32,

    /// The seed of the world, when it is created: random by default
    #[arg(long)]
    seed: Option<u32>,

    /// The type of the world, when it is created
    #[arg(long, value_parser = world_types())]
    world_type: Option<String>,

    /// The biome of a `single-biome` world, by its key, such as `plains`
    #[arg(long)]
    biome: Option<String>,

    /// The game mode of the players of the world, when it is created: survival by default
    #[arg(long, value_parser = game_modes())]
    game_mode: Option<GameMode>,

    /// The difficulty of the world, when it is created: normal by default
    #[arg(long, value_parser = difficulties())]
    difficulty: Option<Difficulty>,

    /// Who may join: anyone by the name it gives, or the accounts of the hub only
    #[arg(long, value_enum, default_value_t = AuthFlag::Offline)]
    auth: AuthFlag,

    /// The hub whose accounts join in `--auth hub`: https://, or http:// on this computer only
    #[arg(long, default_value = DEFAULT_HUB, value_parser = check_hub_url)]
    hub: String,

    /// Runs the hosted world of this id of the hub, whose members are the hub's: needs
    /// `--auth hub`, and the realm token in the environment variable RUSTCRAFT_REALM_TOKEN
    #[arg(long, value_name = "UUID", conflicts_with = "ops")]
    realm: Option<Uuid>,

    /// An address players join this server at, as they type it (`host[:port]`, port 8000 by
    /// default): a proof of an account made for another is refused. Needed with `--auth hub`;
    /// may be given several times
    #[arg(long = "public-address", value_name = "HOST[:PORT]", value_parser = public_address)]
    public_addresses: Vec<String>,

    /// Runs the mods of the pack `network/<NAME>/` of the data folder, its `gameplay.wasm` and
    /// its `worldgen.wasm`, beside those of the packs of the content: a map or a game of the
    /// official network. May be given several times
    #[arg(long = "network-pack", value_name = "NAME", value_parser = network_pack)]
    network_packs: Vec<String>,

    /// Writes nothing: neither the world nor its players are saved, a world already saved
    /// under this name is not read, and every player joins with an empty inventory
    #[arg(long)]
    ephemeral: bool,

    /// Plays the game of the one `--network-pack` on the bench, with a hub of its own on this
    /// computer: an ephemeral void world, each player the account of its name, and a round that
    /// one player may start alone (docs/MINIGAMES.md, "The bench")
    #[arg(long, requires = "network_packs", conflicts_with_all = ["realm", "ephemeral"])]
    bench: bool,
}

/// A name of a network pack: one plain folder name.
fn network_pack(name: &str) -> Result<String, String> {
    let plain = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if plain {
        Ok(name.to_string())
    } else {
        Err(format!("{name} is not the name of a pack"))
    }
}

fn public_address(typed: &str) -> Result<String, String> {
    normalize_address(typed).ok_or_else(|| format!("{typed} is not host[:port]"))
}

/// Whether `address` (`host:port`, normalized) is one that other machines may have too:
/// `localhost`, or a loopback, private, link-local or unspecified IP address.
fn is_local_address(address: &str) -> bool {
    let host = address.rsplit_once(':').map_or(address, |(host, _)| host);
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified()
        }
        Ok(IpAddr::V6(ip)) => {
            ip.is_loopback()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
                || ip.is_unspecified()
        }
        Err(_) => false,
    }
}

/// The local addresses of `addresses` when a public one is among them: a proof made for a
/// server at the same local address elsewhere could then be relayed to this public server.
fn local_beside_public(addresses: &[String]) -> Vec<&str> {
    if addresses.iter().all(|address| is_local_address(address)) {
        return Vec::new();
    }
    addresses
        .iter()
        .map(String::as_str)
        .filter(|address| is_local_address(address))
        .collect()
}

impl Args {
    /// What the options say of a new world, or why they contradict each other.
    fn new_world(&self) -> Result<NewWorldSettings, String> {
        let preset = match (self.world_type.as_deref(), &self.biome) {
            (Some("single-biome"), Some(biome)) => {
                WorldPreset::from_name(&format!("single_biome:{biome}"))
                    .ok_or("--biome is empty")?
                    .into()
            }
            (Some("single-biome"), None) => {
                return Err("--world-type single-biome needs --biome".into())
            }
            (Some(_), Some(_)) | (None, Some(_)) => {
                return Err("--biome goes with --world-type single-biome".into())
            }
            (Some(name), None) => WorldPreset::from_name(&name.replace('-', "_")),
            (None, None) => None,
        };
        Ok(NewWorldSettings {
            seed: self.seed,
            generation: preset.map(|preset| match preset {
                // nothing of the engine's: no village nor dungeon over the maps of the mods
                WorldPreset::Void => WorldGenSettings {
                    preset,
                    villages: false,
                    dungeons: false,
                    ..Default::default()
                },
                preset => WorldGenSettings {
                    preset,
                    ..Default::default()
                },
            }),
            game_mode: self.game_mode,
            difficulty: self.difficulty,
        })
    }
}

/// Reads the content files of `folder` (by default those of the assets and of their packs) for
/// `--check-content`: the lines to print on success, or the error to print. Without a folder,
/// the mods of the packs are loaded too, on the content of the packs.
fn check_content(
    folder: &str,
    assets: Option<String>,
    verbose: bool,
) -> Result<Vec<String>, String> {
    if !folder.is_empty() {
        return shared::content::check(std::path::Path::new(folder), verbose)
            .map_err(|err| err.to_string());
    }
    let paths = get_game_folder_paths(None, assets);
    let folder = shared::content::folder(&paths.assets_folder_path);
    let folder = shared::content::files_folder(&folder).unwrap_or(folder);
    let lines = shared::content::check_packs(&folder, verbose).map_err(|err| err.to_string())?;
    // the names their `init` may ask for; `start`, as `install` would read the content of the
    // source tree first, which a release does not have
    shared::content::start(&folder).map_err(|err| err.to_string())?;
    if let Some(packs) = folder.parent() {
        server::mods::check(packs)?;
    }
    Ok(lines)
}

/// `--precompile-mods`: the `gameplay.wasm` and `worldgen.wasm` of every pack of the content and
/// of the official network, compiled into the cache. Returns how many.
fn precompile_mods(assets: Option<String>) -> Result<usize, String> {
    let paths = get_game_folder_paths(None, assets);
    let folder = shared::content::folder(&paths.assets_folder_path);
    let folder = shared::content::files_folder(&folder).unwrap_or(folder);
    let packs = folder
        .parent()
        .ok_or("the content has no folder of packs")?;
    let mut roots = vec![packs.to_path_buf()];
    roots.extend(packs.parent().map(shared::paths::network_folder));
    let mut files = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            for name in ["gameplay.wasm", "worldgen.wasm"] {
                let file = entry.path().join(name);
                if file.is_file() {
                    files.push(file);
                }
            }
        }
    }
    files.sort();
    server::mods::warm_compiled(&files);
    Ok(files.len())
}

/// The version this binary names itself (`--version`, its log, its telemetry): `RUSTCRAFT_VERSION`
/// of the environment of its build, as `cargo xtask version` prints it (the game's archives and
/// Docker's build argument), else the crate's.
fn build_version() -> &'static str {
    match option_env!("RUSTCRAFT_VERSION") {
        Some(version) if !version.trim().is_empty() => version.trim(),
        _ => env!("CARGO_PKG_VERSION"),
    }
}

/// The commit this binary was built from, for its telemetry (`server::set_build`), read from the
/// environment of its build: Docker passes it as a build argument (`RUSTCRAFT_COMMIT`), GitHub
/// Actions has `GITHUB_SHA`; else `unknown`. No build script reads git: it would run again at
/// each commit and rebuild the server's library, which the game's binary embeds as well.
fn build_commit() -> &'static str {
    match (option_env!("RUSTCRAFT_COMMIT"), option_env!("GITHUB_SHA")) {
        (Some(commit), _) if !commit.trim().is_empty() => commit.trim(),
        (_, Some(sha)) if sha.len() >= 7 => &sha[..7],
        _ => "unknown",
    }
}

fn main() -> ExitCode {
    let dirty = option_env!("RUSTCRAFT_DIRTY") == Some("1");
    server::set_build(build_version(), build_commit(), dirty);
    let args = Args::parse();
    if args.precompile_mods {
        return match precompile_mods(args.assets_folder_path.clone()) {
            Ok(count) => {
                println!("{count} mods compiled");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("error: {err}");
                ExitCode::FAILURE
            }
        };
    }
    if let Some(folder) = &args.check_content {
        return match check_content(folder, args.assets_folder_path.clone(), args.verbose) {
            Ok(lines) => {
                lines.iter().for_each(|line| println!("{line}"));
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("error: {err}");
                ExitCode::FAILURE
            }
        };
    }
    // Built with the client, Bevy opens a span around each run of a system (its `trace`
    // feature, for the client's performance report): refused here, they cost nothing
    bevy::log::tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .finish()
        .with(filter_fn(|meta| {
            !(meta.is_span() && meta.target().starts_with("bevy"))
        }))
        .init();
    info!("Rustcraft server {} ({})", build_version(), build_commit());
    // SIGTERM (`docker stop`) and Ctrl-C save the world and exit; a second signal exits at once
    if let Err(err) = ctrlc::set_handler(|| {
        if server::request_shutdown() {
            std::process::exit(INTERRUPTED_EXIT_CODE);
        }
    }) {
        warn!("Could not catch the stop signals, the world will not be saved on them: {err}");
    }
    let new_world = match args.new_world() {
        Ok(new_world) => new_world,
        Err(err) => {
            error!("{err}");
            return ExitCode::FAILURE;
        }
    };
    let ip = Ipv4Addr::UNSPECIFIED.into();
    let socket = match acquire_socket_by_port(ip, args.port) {
        Ok(socket) => socket,
        Err(err) => {
            error!("Could not listen on UDP port {}: {err}", args.port);
            return ExitCode::FAILURE;
        }
    };
    // The port actually bound, which `--port 0` leaves to the system
    let game_port = socket.local_addr().map_or(args.port, |addr| addr.port());
    // Without a status port the server still runs: the server list shows it offline
    let status = match status_port(game_port) {
        Some(port) => match acquire_socket_by_port(ip, port) {
            Ok(status) => Some(status),
            Err(err) => {
                warn!("Could not listen on UDP port {port} for the status: {err}; the server list will show this server offline");
                None
            }
        },
        None => {
            warn!("UDP port {game_port} has no port next to it for the status; the server list will show this server offline");
            None
        }
    };

    let game_folder_paths = get_game_folder_paths(args.game_folder_path, args.assets_folder_path);
    let content_folder = shared::content::folder(&game_folder_paths.assets_folder_path);
    match shared::content::start(&content_folder) {
        Ok(folder) => info!("Reading the content files of {}", folder.display()),
        Err(err) => {
            error!("The content files cannot be read: {err}");
            return ExitCode::FAILURE;
        }
    }
    let auth = match args.auth {
        AuthFlag::Offline => ServerAuth::Offline,
        AuthFlag::Hub if args.public_addresses.is_empty() => {
            error!("--auth hub needs --public-address: the address players join this server at");
            return ExitCode::FAILURE;
        }
        AuthFlag::Hub => {
            let local = local_beside_public(&args.public_addresses);
            if !local.is_empty() {
                warn!(
                    "--public-address lists local addresses beside public ones: {}. A server at the same address on another network could pass this one the proofs of its players; give them only for a server reached on this network alone",
                    local.join(", ")
                );
            }
            match server::hub::hub_trust(
                &args.hub,
                args.public_addresses.clone(),
                &game_folder_paths.game_folder_path,
            ) {
                Ok(trust) => {
                    server::hub::watch_revocations(&trust);
                    ServerAuth::Hub(trust)
                }
                Err(err) => {
                    error!("{err}");
                    return ExitCode::FAILURE;
                }
            }
        }
    };
    // A hosted world reads its members now: it does not start without them
    let realm = match (args.realm, &auth) {
        (None, _) => None,
        (Some(id), ServerAuth::Hub(trust)) => {
            let Ok(token) = std::env::var(REALM_TOKEN_VARIABLE) else {
                error!("--realm needs the token of the world in {REALM_TOKEN_VARIABLE}");
                return ExitCode::FAILURE;
            };
            match watch_realm(RealmLink::new(&trust.url, id, token), REALM_EVERY) {
                Ok(watch) => Some(watch),
                Err(err) => {
                    error!("{err}");
                    return ExitCode::FAILURE;
                }
            }
        }
        (Some(_), ServerAuth::Offline) => {
            error!("--realm needs --auth hub");
            return ExitCode::FAILURE;
        }
    };
    let config = GameServerConfig {
        world_name: args.world,
        is_solo: false,
        solo_host: None,
        saves: None,
        max_render_distance: args.max_render_distance,
        max_players: args.max_players as usize,
        new_world,
        auth,
        content: shared::ContentSource::WatchedFiles,
        mods: shared::ModSource::Packs,
    };
    if !args.ops.is_empty() {
        let folder = &game_folder_paths.game_folder_path;
        // In hub mode an operator is an account: the hub tells which
        let players = match &config.auth {
            ServerAuth::Offline => Ok(args.ops.iter().map(server::Entry::named).collect()),
            ServerAuth::Hub(trust) => server::hub::resolve_names(&trust.url, &args.ops),
        };
        let added =
            players.and_then(|players| server::Permissions::add_operators(folder, &players));
        if let Err(err) = added {
            error!("{err}");
            return ExitCode::FAILURE;
        }
    }
    if args.bench {
        let [game] = args.network_packs.as_slice() else {
            error!("--bench plays one game: give one --network-pack");
            return ExitCode::FAILURE;
        };
        if !matches!(config.auth, ServerAuth::Offline) {
            error!("--bench needs --auth offline: its hub has no accounts");
            return ExitCode::FAILURE;
        }
        let result =
            server::bench::run_with_status(socket, status, config, game_folder_paths, game);
        return match result {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                error!("{err}");
                ExitCode::FAILURE
            }
        };
    }
    let options =
        match server::ServerOptions::network_packs(&game_folder_paths, &args.network_packs) {
            Ok(network_packs) => server::ServerOptions {
                network_packs,
                ephemeral: args.ephemeral,
                telemetry: server::perf::telemetry::wanted(),
                clock: Default::default(),
                bench: false,
                spawn_at_rim: None,
                park: None,
                habitants: true,
            },
            Err(err) => {
                error!("{err}");
                return ExitCode::FAILURE;
            }
        };
    let result =
        server::init_with_options(socket, status, config, game_folder_paths, realm, options);
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            error!("{err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_world(args: &[&str]) -> Result<NewWorldSettings, String> {
        Args::try_parse_from(["server"].into_iter().chain(args.iter().copied()))
            .map_err(|err| err.to_string())?
            .new_world()
    }

    #[test]
    fn every_world_type_of_the_game_is_taken_in_kebab_case() {
        for name in WorldPreset::NAMES {
            let kebab = name.replace('_', "-");
            let mut args = vec!["--world-type", &kebab];
            if name == "single_biome" {
                args.extend(["--biome", "plains"]);
            }
            let generation = new_world(&args).unwrap().generation;
            assert_eq!(
                generation.map(|g| g.preset.name()).as_deref().map(|n| n
                    .split(':')
                    .next()
                    .unwrap()
                    .to_string()),
                Some(name.to_string())
            );
        }
    }

    #[test]
    fn check_content_takes_a_folder_or_none() {
        let parse = |args: &[&str]| {
            Args::try_parse_from(["server"].into_iter().chain(args.iter().copied()))
                .unwrap()
                .check_content
        };
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&["--check-content"]).as_deref(), Some(""));
        assert_eq!(parse(&["--check-content", "dir"]).as_deref(), Some("dir"));
    }

    #[test]
    fn check_content_reads_the_folder_it_is_given() {
        let source = shared::paths::source_assets().join("content/rustcraft");
        let lines = check_content(source.to_str().unwrap(), None, false).unwrap();
        assert!(lines.last().unwrap().contains("is valid"), "{lines:?}");
        let broken = tempfile::tempdir().unwrap();
        for entry in std::fs::read_dir(&source).unwrap() {
            let path = entry.unwrap().path();
            std::fs::copy(&path, broken.path().join(path.file_name().unwrap())).unwrap();
        }
        std::fs::write(
            broken.path().join("bad.ron"),
            r#"(blocks: {"amber": (lite: 9)})"#,
        )
        .unwrap();
        let error = check_content(broken.path().to_str().unwrap(), None, false).unwrap_err();
        assert!(
            error.contains("bad.ron") && error.contains("lite"),
            "{error}"
        );
    }

    #[test]
    fn check_content_runs_the_init_of_the_mods_of_the_packs() {
        let assets = tempfile::tempdir().unwrap();
        let content = assets.path().join("content");
        let base = content.join("rustcraft");
        std::fs::create_dir_all(&base).unwrap();
        let game = shared::paths::source_assets().join("content/rustcraft");
        for entry in std::fs::read_dir(game).unwrap() {
            let path = entry.unwrap().path();
            std::fs::copy(&path, base.join(path.file_name().unwrap())).unwrap();
        }
        server::mods::testing::copy_pack("probe", &content);
        let assets_path = Some(assets.path().to_str().unwrap().to_string());
        assert!(check_content("", assets_path.clone(), false).is_ok());

        // its worldgen too: a gameplay component is no worldgen
        let worldgen = content.join("probe/worldgen.wasm");
        let fixture = |file| server::mods::testing::fixture("probe", file);
        std::fs::copy(fixture("worldgen.wasm"), &worldgen).unwrap();
        assert!(check_content("", assets_path.clone(), false).is_ok());
        std::fs::copy(fixture("gameplay.wasm"), &worldgen).unwrap();
        let error = check_content("", assets_path.clone(), false).unwrap_err();
        assert!(
            error.starts_with("mod probe: it is not a worldgen component: "),
            "{error}"
        );
        std::fs::remove_file(&worldgen).unwrap();

        std::fs::copy(
            server::mods::testing::fixture("probe", "gameplay_give.wasm"),
            content.join("probe/gameplay.wasm"),
        )
        .unwrap();
        assert_eq!(
            check_content("", assets_path, false),
            Err("mod probe: /give is a command of the game".to_string())
        );
    }

    #[test]
    fn every_game_mode_and_difficulty_of_the_game_is_taken() {
        for mode in GameMode::WORLD_DEFAULTS {
            let settings = new_world(&["--game-mode", mode.name()]).unwrap();
            assert_eq!(settings.game_mode, Some(mode));
        }
        for difficulty in Difficulty::ALL {
            let settings = new_world(&["--difficulty", difficulty.name()]).unwrap();
            assert_eq!(settings.difficulty, Some(difficulty));
        }
    }

    /// The hub's copy of the world settings a hosted world may have.
    mod agent_allowlist {
        include!("../../hub/agent-protocol/src/allowlist.rs");
    }

    #[test]
    fn the_realm_agent_allows_the_world_settings_of_the_game() {
        // neither a single biome, which needs a biome, nor a void, which only the network's
        // realms are, on the agent's own command line
        let world_types: Vec<String> = WorldPreset::NAMES
            .into_iter()
            .filter(|name| !matches!(*name, "single_biome" | "void"))
            .map(|name| name.replace('_', "-"))
            .collect();
        assert_eq!(agent_allowlist::WORLD_TYPES.as_slice(), world_types);
        // not adventure, the mode of the maps of the network, which their mods set
        assert_eq!(
            agent_allowlist::GAME_MODES.as_slice(),
            &GameMode::WORLD_DEFAULTS.map(GameMode::name)[..2]
        );
        assert_eq!(
            agent_allowlist::DIFFICULTIES,
            Difficulty::ALL.map(Difficulty::name)
        );
        for world_type in agent_allowlist::WORLD_TYPES {
            assert!(
                new_world(&["--world-type", world_type]).is_ok(),
                "{world_type}"
            );
        }
    }

    /// The flags the realm agent puts on the command line of a server of the official network
    /// (`hub/realm-agent/src/spec.rs`).
    #[test]
    fn the_flags_of_the_network_are_taken() {
        let args = Args::try_parse_from([
            "server",
            "--network-pack",
            "lobby",
            "--ephemeral",
            "--world-type",
            "void",
        ])
        .unwrap();
        assert_eq!(args.network_packs, ["lobby"]);
        assert!(args.ephemeral);
        let generation = args.new_world().unwrap().generation.unwrap();
        assert_eq!(generation.preset, WorldPreset::Void);
        assert!(!generation.villages && !generation.dungeons);
        let twice = Args::try_parse_from([
            "server",
            "--network-pack",
            "lobby",
            "--network-pack",
            "floor",
        ])
        .unwrap();
        assert_eq!(twice.network_packs, ["lobby", "floor"]);
        for wrong in ["../content", "a/b", ""] {
            assert!(
                Args::try_parse_from(["server", "--network-pack", wrong]).is_err(),
                "{wrong}"
            );
        }
        assert!(!Args::try_parse_from(["server"]).unwrap().ephemeral);
    }

    #[test]
    fn a_biome_goes_with_the_single_biome_type_only() {
        assert!(new_world(&["--world-type", "single-biome"]).is_err());
        assert!(new_world(&["--biome", "plains"]).is_err());
        assert!(new_world(&["--world-type", "archipelago", "--biome", "plains"]).is_err());
        assert!(new_world(&["--world-type", "nonsense"]).is_err());
        assert!(new_world(&["--max-players", "65"]).is_err());
    }

    #[test]
    fn the_hub_and_the_public_addresses_are_checked() {
        let parse = |args: &[&str]| {
            Args::try_parse_from(["server"].into_iter().chain(args.iter().copied()))
        };
        assert!(parse(&["--hub", "http://hub.example"]).is_err());
        assert!(parse(&["--hub", "http://127.0.0.1:8080"]).is_ok());
        let args = parse(&[
            "--public-address",
            "Play.Example.com",
            "--public-address",
            "[::1]:9",
        ])
        .unwrap();
        assert_eq!(args.public_addresses, ["play.example.com:8000", "[::1]:9"]);
        assert!(parse(&["--public-address", "a b"]).is_err());
    }

    #[test]
    fn loopback_private_and_link_local_addresses_are_local() {
        for local in [
            "localhost:8000",
            "a.localhost:8000",
            "127.0.0.1:8000",
            "10.1.2.3:8000",
            "172.16.0.1:8000",
            "192.168.1.10:8000",
            "169.254.0.1:8000",
            "0.0.0.0:8000",
            "[::1]:8000",
            "[fd30:80:81::1]:8000",
            "[fe80::1]:8000",
        ] {
            assert!(is_local_address(local), "{local}");
        }
        for public in [
            "play.example.com:8000",
            "203.0.113.7:8000",
            "172.32.0.1:8000",
            "[2001:db8::1]:8000",
        ] {
            assert!(!is_local_address(public), "{public}");
        }
    }

    #[test]
    fn local_addresses_are_told_only_beside_public_ones() {
        let addresses = |list: &[&str]| list.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        assert!(local_beside_public(&addresses(&["play.example.com:8000"])).is_empty());
        assert!(local_beside_public(&addresses(&["127.0.0.1:8000", "[::1]:8000"])).is_empty());
        assert_eq!(
            local_beside_public(&addresses(&[
                "play.example.com:8000",
                "192.168.1.10:8000",
                "localhost:8000"
            ])),
            ["192.168.1.10:8000", "localhost:8000"]
        );
    }

    #[test]
    fn a_hosted_world_takes_an_id_and_no_operator_option() {
        let parse = |args: &[&str]| {
            Args::try_parse_from(["server"].into_iter().chain(args.iter().copied()))
        };
        let id = "00000000-0000-0000-0000-00000000007a";
        assert_eq!(
            parse(&["--realm", id]).unwrap().realm,
            Some(Uuid::from_u128(0x7a))
        );
        assert!(parse(&["--realm", "nonsense"]).is_err());
        assert!(parse(&["--realm", id, "--op", "Alex"]).is_err());
    }
}
