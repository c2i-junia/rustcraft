//! Telemetry that looks like a week of a few friends playing, for the tests of the admin's pages
//! and of the digest, and for looking at those pages (`scripts/seed-telemetry.sh`).
//!
//! Six players on six machines, two commits (the newer from yesterday), and what the 2026-12-03
//! report found: a cluster of `portal_image` hitches (41, over 3 players, on the newer commit
//! only), slow server ticks spent in `collect_ready` on the lobby, `rebuild_clouds_system`
//! costing a few ms of the main schedule, an old laptop under 30 FPS, and some scattered
//! hitches of other causes.

use std::collections::BTreeMap;

use rand::{rngs::StdRng, Rng, SeedableRng};
use rustcraft_hub::{
    error::AppError,
    telemetry::{self, ServerRealm},
    AppState,
};
use rustcraft_protocol::telemetry::{
    gzip, Build, ClientBatch, Culprit, Display, EventKind, EventSample, Machine, Measure,
    MinuteSample, SecondSample, ServerBatch, ServerHeader, ServerMinuteSample, ServerSample,
    ServerSecondSample, SessionHeader, SessionKind, SlowTickSample, TELEMETRY_SCHEMA,
};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

/// The older commit, and the newer one played the last [`NEW_DAYS`] days.
pub const OLD_COMMIT: &str = "86a9b7df";
pub const NEW_COMMIT: &str = "556d3a91";
pub const NEW_DAYS: i64 = 2;
pub const PORTAL: &str = "client::portal::camera::portal_image";
pub const CLOUDS: &str = "client::world::clouds::rebuild_clouds_system";
pub const MESHING: &str = "client.meshing.system";
pub const COLLECT_READY: &str = "collect_ready";
/// The portal hitches, and the players they hit.
pub const PORTAL_HITCHES: usize = 41;
pub const PORTAL_PLAYERS: usize = 3;

pub struct Player {
    pub name: Option<&'static str>,
    pub gpu: &'static str,
    pub driver: &'static str,
    pub os: &'static str,
    pub cpu: &'static str,
    pub cores: u32,
    pub ram_mib: u32,
    /// Its typical frame, in ms.
    pub frame: f32,
}

pub const PLAYERS: [Player; 6] = [
    Player {
        name: Some("Steve"),
        gpu: "NVIDIA GeForce RTX 4070",
        driver: "570.86.16",
        os: "Arch Linux",
        cpu: "AMD Ryzen 7 7800X3D",
        cores: 16,
        ram_mib: 32_000,
        frame: 7.4,
    },
    Player {
        name: Some("Alex"),
        gpu: "AMD Radeon RX 6600",
        driver: "Mesa 25.2.4",
        os: "Windows 11 (26100)",
        cpu: "Intel Core i5-12400F",
        cores: 12,
        ram_mib: 16_000,
        frame: 11.2,
    },
    Player {
        name: Some("Noor"),
        gpu: "NVIDIA GeForce GTX 1060 6GB",
        driver: "566.36",
        os: "Windows 10 (19045)",
        cpu: "Intel Core i7-7700",
        cores: 8,
        ram_mib: 16_000,
        frame: 15.1,
    },
    Player {
        name: None,
        gpu: "Intel(R) UHD Graphics 620",
        driver: "31.0.101.2125",
        os: "Windows 11 (22631)",
        cpu: "Intel Core i5-8250U",
        cores: 8,
        ram_mib: 8_000,
        frame: 37.5,
    },
    Player {
        name: None,
        gpu: "AMD Radeon 780M",
        driver: "Mesa 25.2.4",
        os: "Fedora Linux 43",
        cpu: "AMD Ryzen 7 8840U",
        cores: 16,
        ram_mib: 32_000,
        frame: 13.8,
    },
    Player {
        name: Some("Kai"),
        gpu: "NVIDIA GeForce RTX 4070",
        driver: "566.36",
        os: "Windows 11 (26100)",
        cpu: "AMD Ryzen 5 7600",
        cores: 12,
        ram_mib: 32_000,
        frame: 8.1,
    },
];

/// How much to seed: days back from today, and the minutes of each session.
#[derive(Clone, Copy)]
pub struct Size {
    pub days: i64,
    pub minutes: u32,
}

impl Size {
    /// Small enough for a test.
    pub const TEST: Size = Size {
        days: 4,
        minutes: 10,
    };
    /// A week of evenings, for the eyes.
    pub const WEEK: Size = Size {
        days: 7,
        minutes: 18,
    };
}

/// What was seeded.
pub struct Seeded {
    pub installations: Vec<(Uuid, Option<Uuid>)>,
    pub sessions: Vec<Uuid>,
    pub server_sessions: Vec<Uuid>,
    pub lobby: Uuid,
    pub snapshots: Vec<Uuid>,
}

async fn new_account(db: &PgPool, name: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO accounts (id, username, display_name) VALUES ($1, $2, $2)")
        .bind(id)
        .bind(name)
        .execute(db)
        .await
        .unwrap();
    id
}

async fn new_realm(db: &PgPool, name: &str, kind: &str, game: Option<&str>) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO realms (id, name, kind, game) VALUES ($1, $2, $3, $4)")
        .bind(id)
        .bind(name)
        .bind(kind)
        .bind(game)
        .execute(db)
        .await
        .unwrap();
    id
}

async fn new_installation(db: &PgPool, account: Option<Uuid>) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO telemetry_installations (id, key_hash, account_id) VALUES ($1, $2, $3)",
    )
    .bind(id)
    .bind(&[0u8; 32][..])
    .bind(account)
    .execute(db)
    .await
    .unwrap();
    id
}

fn header(player: &Player, commit: &str, kind: SessionKind, realm: Option<Uuid>) -> SessionHeader {
    SessionHeader {
        build: Build {
            version: "0.1.0".into(),
            commit: commit.into(),
            dirty: false,
            profile: "release".into(),
        },
        machine: Machine {
            os: player.os.into(),
            cpu: player.cpu.into(),
            cores: player.cores,
            ram_mib: player.ram_mib,
            gpu: player.gpu.into(),
            driver: player.driver.into(),
            backend: if player.os.starts_with("Windows") && player.gpu.contains("Intel") {
                "Dx12".into()
            } else {
                "Vulkan".into()
            },
            display: Some(Display {
                width: 2560,
                height: 1440,
                refresh_hz: Some(144.),
                scale: 1.,
            }),
        },
        kind,
        realm,
        game: None,
        port: None,
        settings: BTreeMap::from([
            ("render_distance".into(), "24".into()),
            ("shaders".into(), "high".into()),
            ("vsync".into(), "off".into()),
        ]),
    }
}

fn measure(name: &str, place: &str, total_ms: f32, runs: u32, max_ms: f32) -> Measure {
    Measure {
        name: name.into(),
        place: Some(place.into()),
        total_ms,
        runs,
        max_ms,
    }
}

/// One session: its seconds, minutes and events, `portal` hitches among them.
fn session_data(
    rng: &mut StdRng,
    player: &Player,
    seconds: u32,
    portal: usize,
    solo: bool,
) -> (Vec<SecondSample>, Vec<MinuteSample>, Vec<EventSample>) {
    let mut samples: Vec<SecondSample> = (1..=seconds)
        .map(|t| {
            let loading = t <= 8;
            let p50 = if loading {
                player.frame * 2.5
            } else {
                player.frame * rng.gen_range(0.9..1.12)
            };
            let frames = (1000. / p50).min(240.) as u32;
            SecondSample {
                t: t as f32,
                frames,
                frame_p50: p50,
                frame_p95: p50 * rng.gen_range(1.15..1.45),
                frame_p99: p50 * rng.gen_range(1.5..1.9),
                frame_max: p50 * rng.gen_range(1.9..2.6),
                main_p50: p50 * 0.55,
                main_p95: p50 * 0.75,
                phases: [0.3, 0.6, p50 * 0.25, p50 * 0.2, 0.2],
                outside: [p50 * 0.2, 0.9, 0.4],
                render: Some(p50 * 0.8),
                gpu: Some(p50 * 0.7),
                hitches: 0,
                chunks: 9000 + t * 3,
                backlog: if loading { 400 } else { rng.gen_range(0..20) },
                entities: 21_000,
                visible_meshes: 1200,
                visible_triangles: 4_200_000,
                rss_mib: 1300. + t as f32 * 0.2,
                cpu_busy: 35.,
                cpu_game: 22.,
                render_distance: 24,
                state: if loading { "PreGameLoading" } else { "Game" }.into(),
                ui: "none".into(),
                position: Some([t as f32 * 3., 70., -40.]),
                speed: 4.3,
                flying: false,
                rtt_ms: (!solo).then_some(38.),
                loss: (!solo).then_some(0.),
                server: solo.then(|| ServerSample {
                    ticks: 20,
                    tick_p50: 4.,
                    tick_max: 9.,
                    busy: 0.12,
                    chunks_loaded: 12_000,
                    players: 1,
                    ..Default::default()
                }),
            }
        })
        .collect();
    let mut events = vec![EventSample {
        t: 9.,
        kind: EventKind::State { to: "Game".into() },
    }];
    let hitch = |samples: &mut Vec<SecondSample>, t: u32, ms: f32, culprit: Culprit| {
        let top = match &culprit {
            Culprit::System(name) | Culprit::Zone(name) => vec![(name.clone(), ms * 0.7)],
            Culprit::Render => vec![("wait render".to_owned(), ms * 0.6)],
            Culprit::Unknown => vec![],
        };
        let second = &mut samples[(t - 1) as usize];
        second.hitches += 1;
        second.frame_max = second.frame_max.max(ms);
        EventSample {
            t: t as f32 - 0.4,
            kind: EventKind::Hitch {
                frame_ms: ms,
                main_ms: ms * 0.8,
                render_ms: 6.,
                culprit,
                top,
            },
        }
    };
    // the portals: placed in bursts after the second minute
    let first = (seconds / 3).max(10);
    for i in 0..portal {
        let t = (first + i as u32 * 4).min(seconds);
        let ms = rng.gen_range(80.0..212.0);
        events.push(hitch(&mut samples, t, ms, Culprit::System(PORTAL.into())));
        if i == 2 {
            events.push(EventSample {
                t: t as f32 + 1.,
                kind: EventKind::Mark,
            });
        }
    }
    // scattered hitches of other causes
    for _ in 0..(seconds / 90) {
        let t = rng.gen_range(10..=seconds);
        let (ms, culprit) = match rng.gen_range(0..4) {
            0 => (rng.gen_range(40.0..70.0), Culprit::Zone(MESHING.into())),
            1 => (rng.gen_range(36.0..48.0), Culprit::Render),
            2 => (rng.gen_range(34.0..45.0), Culprit::System(CLOUDS.into())),
            _ => (rng.gen_range(34.0..40.0), Culprit::Unknown),
        };
        events.push(hitch(&mut samples, t, ms, culprit));
    }
    events.sort_by(|a, b| a.t.total_cmp(&b.t));
    let minutes = (0..seconds.div_ceil(60))
        .map(|m| {
            let from = m * 60 + 1;
            let to = ((m + 1) * 60).min(seconds);
            let frames: u32 = samples[(from - 1) as usize..to as usize]
                .iter()
                .map(|s| s.frames)
                .sum();
            let portal_ms: f32 = events
                .iter()
                .filter(|e| e.t >= from as f32 - 1. && e.t < to as f32)
                .filter_map(|e| match &e.kind {
                    EventKind::Hitch {
                        frame_ms,
                        culprit: Culprit::System(name),
                        ..
                    } if name == PORTAL => Some(frame_ms * 0.7),
                    _ => None,
                })
                .sum();
            let mut systems = vec![
                measure(
                    "bevy_render::renderer::render_system",
                    "render",
                    frames as f32 * player.frame * 0.45,
                    frames,
                    player.frame * 1.4,
                ),
                measure(
                    CLOUDS,
                    "Update",
                    frames as f32 * 0.18 + 4. * 6.,
                    frames,
                    12.5,
                ),
                measure(
                    "bevy_ui::layout::ui_layout_system",
                    "PostUpdate",
                    frames as f32 * 1.0,
                    frames,
                    2.4,
                ),
                measure(
                    "client::world::rendering::render::mesh_chunks",
                    "Update",
                    frames as f32 * 0.6,
                    frames,
                    9.,
                ),
            ];
            if portal_ms > 0. {
                systems.push(measure(PORTAL, "Update", portal_ms, frames, portal_ms));
            }
            systems.sort_by(|a, b| b.total_ms.total_cmp(&a.total_ms));
            MinuteSample {
                t: (m * 60) as f32,
                systems,
                zones: vec![
                    measure(MESHING, "Update", frames as f32 * 0.5, frames, 22.),
                    measure(
                        "client.net.apply_messages",
                        "PreUpdate",
                        frames as f32 * 0.3,
                        frames,
                        8.,
                    ),
                ],
                passes: vec![
                    measure(
                        "main_opaque_pass_3d",
                        "gpu",
                        frames as f32 * player.frame * 0.4,
                        frames,
                        player.frame,
                    ),
                    measure(
                        "shadow_pass",
                        "gpu",
                        frames as f32 * player.frame * 0.15,
                        frames,
                        player.frame * 0.4,
                    ),
                ],
                messages: vec![("WorldUpdate".into(), 1200), ("PlayerUpdate".into(), 600)],
            }
        })
        .collect();
    (samples, minutes, events)
}

/// The batches of a session, a minute each, as the game sends them.
fn batches(
    session: Uuid,
    started: OffsetDateTime,
    header: SessionHeader,
    (seconds, minutes, events): (Vec<SecondSample>, Vec<MinuteSample>, Vec<EventSample>),
) -> Vec<ClientBatch> {
    let count = minutes.len().max(1);
    (0..count)
        .map(|i| {
            let from = (i * 60) as f32;
            let to = ((i + 1) * 60) as f32;
            let last = i + 1 == count;
            ClientBatch {
                schema: TELEMETRY_SCHEMA,
                session,
                seq: i as u32,
                started_at_ms: (started.unix_timestamp_nanos() / 1_000_000) as i64,
                header: (i == 0).then(|| header.clone()),
                seconds: seconds
                    .iter()
                    .filter(|s| s.t > from && (s.t <= to || last))
                    .cloned()
                    .collect(),
                minutes: minutes.get(i).cloned().into_iter().collect(),
                events: events
                    .iter()
                    .filter(|e| e.t >= from && (e.t < to || last))
                    .cloned()
                    .collect(),
                ended: last,
            }
        })
        .collect()
}

/// A server of the lobby or a game: its seconds, minutes and their slow ticks, `slow` of them
/// spent in `collect_ready`.
fn server_batches(
    rng: &mut StdRng,
    session: Uuid,
    started: OffsetDateTime,
    commit: &str,
    game: Option<&str>,
    seconds: u32,
    slow: usize,
) -> Vec<ServerBatch> {
    let count = seconds.div_ceil(60);
    let cluster = (count / 2) as usize;
    (0..count)
        .map(|m| {
            let range = (m * 60 + 1)..=((m + 1) * 60).min(seconds);
            let slow_ticks: Vec<SlowTickSample> = if m as usize == cluster {
                (0..slow)
                    .map(|i| {
                        let ms = rng.gen_range(60.0..68.0);
                        SlowTickSample {
                            t: (m * 60 + 5 + i as u32 * 2) as f32,
                            ms,
                            work: vec![
                                (COLLECT_READY.into(), ms - 6.),
                                ("broadcast_world".into(), 3.5),
                                ("mods".into(), 1.2),
                            ],
                        }
                    })
                    .collect()
            } else if m % 10 == 5 {
                vec![SlowTickSample {
                    t: (m * 60 + 30) as f32,
                    ms: rng.gen_range(52.0..58.0),
                    work: vec![("save".into(), 41.), ("broadcast_world".into(), 4.)],
                }]
            } else {
                vec![]
            };
            let seconds = range
                .map(|t| {
                    let slow_here = slow_ticks.iter().filter(|s| s.t as u32 == t).count() as u32;
                    ServerSecondSample {
                        t: t as f32,
                        ticks: 20,
                        tick_p50: rng.gen_range(5.0..8.0),
                        tick_p95: rng.gen_range(9.0..14.0),
                        tick_max: if slow_here > 0 { 66. } else { 18. },
                        busy: 0.18,
                        slow_ticks: slow_here,
                        players: 3,
                        mobs: 40,
                        chunks_loaded: 14_000,
                        generation_queue: if slow_here > 0 { 900 } else { 12 },
                        generated_s: 30.,
                        read_s: if slow_here > 0 { 800. } else { 20. },
                        sent_kib_s: 380.,
                    }
                })
                .collect();
            ServerBatch {
                schema: TELEMETRY_SCHEMA,
                session,
                seq: m,
                started_at_ms: (started.unix_timestamp_nanos() / 1_000_000) as i64,
                header: (m == 0).then(|| ServerHeader {
                    build: Build {
                        version: "0.1.0".into(),
                        commit: commit.into(),
                        dirty: false,
                        profile: "release".into(),
                    },
                    game: game.map(str::to_owned),
                    os: "Debian GNU/Linux 12".into(),
                    cpu: "AMD EPYC 7282".into(),
                    cores: 8,
                    ram_mib: 16_000,
                }),
                seconds,
                minutes: vec![ServerMinuteSample {
                    t: (m * 60) as f32,
                    work: vec![
                        measure(
                            COLLECT_READY,
                            "tick",
                            if m as usize == cluster { 1080. } else { 360. },
                            1200,
                            62.,
                        ),
                        measure("broadcast_world", "tick", 240., 1200, 4.),
                        measure("mobs.behavior", "tick", 180., 1200, 2.),
                    ],
                    mods: vec![
                        measure("lobby.tick", "gameplay", 90., 1200, 1.4),
                        measure("lobby.on_join", "gameplay", 12., 3, 6.),
                    ],
                    slow_ticks,
                }],
                ended: m + 1 == count,
            }
        })
        .collect()
}

/// Seeds `size` of telemetry through the hub's own storing, then runs the retention, which rolls
/// the finished days up. With `report`, the snapshots hold that report's JSON.
pub async fn seed(state: &AppState, size: Size, report: Option<&[u8]>) -> Result<Seeded, AppError> {
    let db = &state.db;
    let mut rng = StdRng::seed_from_u64(20261203);
    let now = OffsetDateTime::now_utc();
    let lobby = new_realm(db, "Lobby", "lobby", None).await;
    let arena = new_realm(db, "Arena", "game", Some("arena")).await;
    let mut installations = Vec::new();
    for player in &PLAYERS {
        let account = match player.name {
            Some(name) => Some(new_account(db, name).await),
            None => None,
        };
        installations.push((new_installation(db, account).await, account));
    }
    let mut sessions = Vec::new();
    let mut server_sessions = Vec::new();
    let mut snapshots = Vec::new();
    let mut portal_left = [14usize, 14, 13];
    for days_ago in (0..size.days).rev() {
        let commit = if days_ago < NEW_DAYS {
            NEW_COMMIT
        } else {
            OLD_COMMIT
        };
        // the evening of that day: well past for today
        let evening = now - time::Duration::days(days_ago) - time::Duration::hours(2);
        let seconds = size.minutes * 60;
        for (index, player) in PLAYERS.iter().enumerate() {
            if (index as i64 + days_ago) % 4 == 3 {
                continue;
            }
            // Kai plays on the official server since the newer commit
            let official = index == 5 && days_ago < NEW_DAYS;
            let started = evening - time::Duration::minutes(index as i64 * 7);
            // the portals of the newer commit: spread over its days for the first three players
            let portal = if commit == NEW_COMMIT && index < PORTAL_PLAYERS {
                let share = portal_left[index].div_ceil(days_ago as usize + 1);
                portal_left[index] -= share;
                share
            } else {
                0
            };
            let session = Uuid::new_v4();
            let (kind, realm) = if official {
                (SessionKind::Official, Some(lobby))
            } else {
                (SessionKind::Solo, None)
            };
            let data = session_data(&mut rng, player, seconds, portal, !official);
            let (installation, account) = installations[index];
            for batch in batches(session, started, header(player, commit, kind, realm), data) {
                telemetry::store_batch(state, installation, account, &batch).await?;
            }
            sessions.push(session);
            if portal > 0 && snapshots.len() < 3 {
                // at the first portal hitch, as the game sends one
                let t = f64::from((seconds / 3).max(10)) + 1.;
                snapshots.push(snapshot(state, session, t, report).await);
            }
        }
        // the lobby and an arena, beside the official sessions of the newer commit
        if days_ago < NEW_DAYS {
            for (realm, game, slow) in [(lobby, None, 12), (arena, Some("arena"), 2)] {
                let session = Uuid::new_v4();
                let started = evening - time::Duration::minutes(40);
                let realm = ServerRealm {
                    id: realm,
                    game: game.map(str::to_owned),
                };
                for batch in server_batches(
                    &mut rng,
                    session,
                    started,
                    commit,
                    game,
                    (size.minutes + 45) * 60,
                    slow,
                ) {
                    telemetry::store_server_batch(state, &realm, &batch).await?;
                }
                server_sessions.push(session);
            }
        }
    }
    telemetry::run_retention(db, state.telemetry.dir.as_deref(), now).await?;
    Ok(Seeded {
        installations,
        sessions,
        server_sessions,
        lobby,
        snapshots,
    })
}

/// A snapshot of `session`, written as the route writes it.
async fn snapshot(state: &AppState, session: Uuid, t: f64, report: Option<&[u8]>) -> Uuid {
    let dir = state.telemetry.dir.clone().unwrap();
    let id = Uuid::new_v4();
    let bytes = gzip(report.unwrap_or(br#"{"header":{"session":"seeded"},"seconds":[]}"#));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{id}.json.gz")), &bytes).unwrap();
    sqlx::query(
        "INSERT INTO telemetry_snapshots (id, session_id, at, reason, bytes, path) \
         SELECT $1, $2, started_at + make_interval(secs => $3), 'mark', $4, $5 \
         FROM telemetry_sessions WHERE id = $2",
    )
    .bind(id)
    .bind(session)
    .bind(t)
    .bind(bytes.len() as i64)
    .bind(format!("{id}.json.gz"))
    .execute(&state.db)
    .await
    .unwrap();
    id
}
