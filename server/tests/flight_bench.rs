//! A benchmark of the server as a solo player sees it while flying: a real server with the
//! Abyss loaded, a new world of seed 7, a client at render distance 31 that hovers for the join,
//! then flies at a sprint (40 blocks/s) toward the shaft of the Abyss and past it. Beside them,
//! a thread stands for the client's main thread: it does 8 ms of work every 16.7 ms, and its
//! time tells how much the server leaves of the machine to a frame. Run it in release:
//!
//! ```sh
//! scripts/build-mods.sh abyss
//! cargo test -p server --release --no-default-features --test it -- --ignored --nocapture flight_bench::
//! ```
//!
//! `BENCH_RD` sets the render distance (31), `BENCH_JOIN` and `BENCH_FLY` the seconds of the two
//! phases (10 and 40).

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use bevy::math::Vec3;
use bevy::transform::components::Transform;
use shared::messages::{
    ClientToServerMessage, NetworkAction, PlayerFrameInput, ServerToClientMessage,
};
use shared::{
    payload_to_game_message, ContentSource, GameFolderPaths, GameServerConfig, ModSource,
    NewWorldSettings, STC_AUTH_CHANNEL, STC_CHUNK_DATA_CHANNEL, STC_MOB_MOTION_CHANNEL,
    STC_STANDARD_CHANNEL,
};

use crate::pack_harness;
use pack_harness::*;

const SEED: u32 = 7;
const WORLDGEN: &str = "server.worldgen.chunk";

fn env_or(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

/// `start_server`, with the limit of the render distance of a solo world (64).
fn start(paths: &GameFolderPaths) -> (std::net::SocketAddr, thread::JoinHandle<()>) {
    let socket =
        server::acquire_local_ephemeral_udp_socket(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
    let addr = socket.local_addr().unwrap();
    let config = GameServerConfig {
        world_name: WORLD.to_string(),
        is_solo: true,
        solo_host: None,
        saves: None,
        max_render_distance: 64,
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

/// The `q` quantile of `samples`.
fn quantile(samples: &[f64], q: f64) -> f64 {
    if samples.is_empty() {
        return 0.;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted[((sorted.len() - 1) as f64 * q).round() as usize]
}

fn spread(samples: &[f64]) -> String {
    format!(
        "p50 {:.2} p99 {:.2} max {:.2} (n {})",
        quantile(samples, 0.5),
        quantile(samples, 0.99),
        quantile(samples, 1.),
        samples.len()
    )
}

/// The CPU time of the process so far (user and system), in seconds.
fn cpu_seconds() -> f64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    // the fields after the name, which is in parentheses
    let fields: Vec<&str> = stat
        .rsplit_once(')')
        .map(|(_, rest)| rest.split_whitespace().collect())
        .unwrap_or_default();
    let ticks = |i: usize| {
        fields
            .get(i)
            .and_then(|f| f.parse::<f64>().ok())
            .unwrap_or(0.)
    };
    // utime and stime are fields 14 and 15, the 12th and 13th after the name
    (ticks(11) + ticks(12)) / 100.
}

fn rss_mib() -> f64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))
        .and_then(|kb| kb.trim().trim_end_matches("kB").trim().parse::<f64>().ok())
        .map_or(0., |kb| kb / 1024.)
}

fn threads() -> usize {
    std::fs::read_dir("/proc/self/task").map_or(0, |dir| dir.count())
}

/// Work that takes about `ms` on an idle core, as a frame of the client's main thread does.
fn work(rounds: u64) -> u64 {
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    for i in 0..rounds {
        x = std::hint::black_box(x.rotate_left(5) ^ i).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    }
    x
}

fn calibrate(ms: f64) -> u64 {
    let rounds = 1_000_000;
    let mut best = f64::MAX;
    for _ in 0..5 {
        let start = Instant::now();
        std::hint::black_box(work(rounds));
        best = best.min(start.elapsed().as_secs_f64() * 1e3);
    }
    (rounds as f64 * ms / best) as u64
}

/// What one phase measured.
#[derive(Default)]
struct Phase {
    ticks: Vec<f64>,
    worldgen: Vec<f64>,
    frames: Vec<f64>,
    chunks_per_second: Vec<f64>,
    kib_per_second: Vec<f64>,
    /// Each second, how many chunks ahead of the player along its path (east, at its height)
    /// the client holds without a hole, from its own chunk.
    ahead: Vec<f64>,
    cpu: f64,
    wall: f64,
}

impl Phase {
    fn print(&self, name: &str) {
        println!("== {name} ({:.0} s)", self.wall);
        println!("  server tick ms        {}", spread(&self.ticks));
        println!(
            "  ticks over 50 ms      {}",
            self.ticks.iter().filter(|&&t| t > 50.).count()
        );
        println!("  worldgen ms per chunk {}", spread(&self.worldgen));
        println!(
            "  chunks generated/s    {:.0}",
            self.worldgen.len() as f64 / self.wall
        );
        println!(
            "  chunks received/s     mean {:.0}, max {:.0}",
            self.chunks_per_second.iter().sum::<f64>() / self.chunks_per_second.len().max(1) as f64,
            quantile(&self.chunks_per_second, 1.)
        );
        println!(
            "  KiB received/s        mean {:.0}, max {:.0}",
            self.kib_per_second.iter().sum::<f64>() / self.kib_per_second.len().max(1) as f64,
            quantile(&self.kib_per_second, 1.)
        );
        println!(
            "  chunks held ahead     {} (of the render distance, on the path, no hole)",
            spread(&self.ahead)
        );
        println!("  main thread 8 ms work {}", spread(&self.frames));
        println!(
            "  frames over 16.7 ms   {}",
            self.frames.iter().filter(|&&t| t > 16.7).count()
        );
        println!(
            "  CPU                   {:.2} cores busy on average",
            self.cpu / self.wall
        );
    }
}

#[test]
#[ignore = "benchmark: run it in release with --ignored"]
fn bench_flight() {
    let distance = env_or("BENCH_RD", 31) as u32;
    let join_seconds = env_or("BENCH_JOIN", 10);
    let fly_seconds = env_or("BENCH_FLY", 40);

    let rounds = calibrate(8.);
    let (_tmp, paths) = game_folder(&source_content().join("abyss"), "abyss");
    let centre = locate(&paths, SEED, "abyss");
    // 1200 blocks west of the shaft, 100 over the sea, flying east toward it
    let at = Vec3::new(centre.x as f32 - 1200., 100., centre.z as f32 + 0.5);
    put_player(&paths, at);
    println!("shaft at {centre}, starting at {at}, render distance {distance}");

    shared::perf::set_enabled(true);
    shared::perf::keep_samples(WORLDGEN);
    let (addr, server) = start(&paths);
    let mut client = TestClient::join(addr, "delver");
    client.send(ClientToServerMessage::SetRenderDistance(distance));

    // the client's main thread, starved or not
    let stop = Arc::new(AtomicBool::new(false));
    let frames = Arc::new(Mutex::new(Vec::new()));
    let main_thread = {
        let (stop, frames) = (stop.clone(), frames.clone());
        thread::spawn(move || {
            let period = Duration::from_micros(16_667);
            while !stop.load(Ordering::Relaxed) {
                let start = Instant::now();
                std::hint::black_box(work(rounds));
                frames
                    .lock()
                    .unwrap()
                    .push(start.elapsed().as_secs_f64() * 1e3);
                thread::sleep(period.saturating_sub(start.elapsed()));
            }
        })
    };

    let east = Transform::default().looking_to(Vec3::X, Vec3::Y);
    let mut phases = [Phase::default(), Phase::default()];
    let start = Instant::now();
    let mut second_start = Instant::now();
    let mut phase_start = (Instant::now(), cpu_seconds());
    let (mut chunks, mut bytes) = (0usize, 0usize);
    let mut last_input = Instant::now();
    let total = join_seconds + fly_seconds;
    let mut seen_threads = HashSet::new();
    let mut max_threads = 0;
    let mut position = at;
    // the chunks the client holds
    let mut held: HashSet<bevy::math::IVec3> = HashSet::new();
    while start.elapsed().as_secs() < total {
        let flying = start.elapsed().as_secs() >= join_seconds;
        let phase = &mut phases[flying as usize];
        // the inputs of a client at 60 frames a second
        while last_input.elapsed() >= Duration::from_micros(16_667) {
            last_input += Duration::from_micros(16_667);
            let inputs = if flying {
                [NetworkAction::MoveForward, NetworkAction::Sprint].into()
            } else {
                Default::default()
            };
            client.input(PlayerFrameInput {
                delta_ms: 17,
                inputs,
                camera: east,
                ..Default::default()
            });
        }
        let dt = client.last_pump.elapsed();
        client.last_pump = Instant::now();
        client.client.update(dt);
        if client.transport.update(dt, &mut client.client).is_ok() {
            for channel in [
                STC_STANDARD_CHANNEL,
                STC_MOB_MOTION_CHANNEL,
                STC_CHUNK_DATA_CHANNEL,
                STC_AUTH_CHANNEL,
            ] {
                while let Some(payload) = client.client.receive_message(channel) {
                    bytes += payload.len();
                    let message: ServerToClientMessage = payload_to_game_message(&payload).unwrap();
                    match message {
                        ServerToClientMessage::WorldUpdate(update) => {
                            chunks += update.new_map.len();
                            held.extend(update.new_map.keys());
                        }
                        ServerToClientMessage::ChunkUnloads(gone) => {
                            for chunk in gone {
                                held.remove(&chunk);
                            }
                        }
                        ServerToClientMessage::PlayerUpdate(update) if update.id == CLIENT_ID => {
                            position = update.movement.position;
                        }
                        _ => {}
                    }
                }
            }
            let _ = client.transport.send_packets(&mut client.client);
        }
        if second_start.elapsed() >= Duration::from_secs(1) {
            second_start += Duration::from_secs(1);
            let perf = server::perf::take();
            let ticks: Vec<f64> = perf.runs.iter().filter(|r| r.1 > 0).map(|r| r.0).collect();
            let worldgen = shared::perf::take_samples(WORLDGEN);
            let scopes = shared::perf::take_scopes();
            let frames = std::mem::take(&mut *frames.lock().unwrap());
            max_threads = max_threads.max(threads());
            if let Ok(dir) = std::fs::read_dir("/proc/self/task") {
                for task in dir.flatten() {
                    let comm =
                        std::fs::read_to_string(task.path().join("comm")).unwrap_or_default();
                    seen_threads.insert(comm.trim().to_string());
                }
            }
            let own = shared::world::world_position_to_chunk_position(position);
            let ahead = (0..=distance as i32)
                .take_while(|&dx| held.contains(&(own + bevy::math::IVec3::X * dx)))
                .count()
                .saturating_sub(1);
            let zones: Vec<String> = scopes
                .iter()
                .filter(|s| s.name.starts_with("server.") && s.total_ms > 5.)
                .map(|s| {
                    format!(
                        "{} {:.0}/{:.0}",
                        s.name.trim_start_matches("server."),
                        s.total_ms,
                        s.max_ms
                    )
                })
                .collect();
            println!(
                "t {:3} {} x {:6.0}: ahead {:2}, tick max {:6.1}, gen {:4} max {:6.1}, rcv {:5} chunks {:5} KiB, frame max {:5.1}, rss {:5.0} MiB, server: {} loaded, {} dirty, {} in flight, {} dropped | {}",
                start.elapsed().as_secs(),
                if flying { "fly " } else { "join" },
                position.x - centre.x as f32,
                ahead,
                quantile(&ticks, 1.),
                worldgen.len(),
                quantile(&worldgen, 1.),
                chunks,
                bytes / 1024,
                quantile(&frames, 1.),
                rss_mib(),
                perf.chunks_loaded,
                perf.dirty_chunks,
                perf.generation_in_flight,
                perf.chunks_dropped,
                zones.join(", ")
            );
            phase.ticks.extend(ticks);
            phase.worldgen.extend(worldgen);
            phase.frames.extend(frames);
            phase.chunks_per_second.push(chunks as f64);
            phase.kib_per_second.push(bytes as f64 / 1024.);
            phase.ahead.push(ahead as f64);
            (chunks, bytes) = (0, 0);
            phase.wall = phase_start.0.elapsed().as_secs_f64();
            phase.cpu = cpu_seconds() - phase_start.1;
            if !flying && start.elapsed().as_secs() >= join_seconds {
                phase_start = (Instant::now(), cpu_seconds());
            }
        }
        thread::sleep(Duration::from_millis(2));
    }
    stop.store(true, Ordering::Relaxed);
    main_thread.join().unwrap();
    phases[0].print("join, hovering");
    phases[1].print("flying at 40 blocks/s");
    let mut names: Vec<String> = seen_threads.into_iter().collect();
    names.sort();
    println!(
        "threads: at most {max_threads} in the process; rss at the end {:.0} MiB; names {}",
        rss_mib(),
        names.join(", ")
    );
    client.exit(server);
}

/// The chunks a player flying through the Abyss at height 100 has generated, from the lip to
/// the centre, on one thread: the time of the engine and of the Abyss's worldgen for each, the
/// generator made as the server makes it. Run it as `bench_flight`, `--exact flight_bench::bench_abyss_chunks`.
#[test]
#[ignore = "benchmark: run it in release with --ignored"]
fn bench_abyss_chunks() {
    let (_tmp, paths) = game_folder(&source_content().join("abyss"), "abyss");
    let centre = locate(&paths, SEED, "abyss");
    let generator = generator(&paths, SEED);
    let chunk = centre.div_euclid(bevy::math::IVec3::splat(16));
    // a band 9 chunks wide from 24 chunks west of the centre to the centre, y -2 to 14 (the
    // vertical render distance around a player at height 100)
    let mut chunks = Vec::new();
    for dx in -24..=0 {
        for dz in -4..=4 {
            for y in -2..=14 {
                chunks.push(bevy::math::IVec3::new(chunk.x + dx, y, chunk.z + dz));
            }
        }
    }
    shared::perf::set_enabled(true);
    shared::perf::keep_samples(WORLDGEN);
    shared::perf::keep_samples("server.worldgen.mods");
    // the instance of this thread, laid out once
    generator.generate_chunk(chunk);
    let _ = shared::perf::take_samples(WORLDGEN);
    let _ = shared::perf::take_samples("server.worldgen.mods");
    let start = Instant::now();
    let mut checksum = std::hash::DefaultHasher::new();
    for &c in &chunks {
        let made = generator.generate_chunk(c);
        for (pos, block) in made.iter() {
            std::hash::Hash::hash(&(c, pos, block.id.index() as u32), &mut checksum);
        }
    }
    let wall = start.elapsed().as_secs_f64() * 1e3;
    let all = shared::perf::take_samples(WORLDGEN);
    let mods = shared::perf::take_samples("server.worldgen.mods");
    println!(
        "{} chunks in {wall:.0} ms ({:.3} ms a chunk): chunk {}; of which the mod {} (sum {:.0} ms), checksum {:016x}",
        chunks.len(),
        wall / chunks.len() as f64,
        spread(&all),
        spread(&mods),
        mods.iter().sum::<f64>(),
        std::hash::Hasher::finish(&checksum)
    );
}
