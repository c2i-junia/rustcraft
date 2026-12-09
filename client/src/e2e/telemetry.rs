//! Telemetry: with "Send performance data" on, a stay in a world goes to a stand-in for the hub
//! as batches, the first with the session's header, the last once the player left; off, nothing
//! goes. The batches go every few seconds here instead of every minute.

use std::time::Duration;

use accesskit::Role;
use rustcraft_protocol::telemetry::{gunzip_limited, ClientBatch, SessionKind, TELEMETRY_HEADER};

use super::harness::{Harness, Options, SERVER, STARTUP};
use super::locator::Locator as L;
use super::seed::GameFolder;
use crate::account::test_hub::{Canned, TestHub};
use crate::perf_report::recorder::Recorder;
use crate::perf_report::telemetry::{send, TelemetryConfig, FOLDER};
use crate::perf_report::REPORTS_FOLDER;
use crate::state::GameState;

fn hub() -> TestHub {
    TestHub::routes(vec![
        (
            "POST",
            "/v1/telemetry/installations".into(),
            vec![Canned::ok(
                r#"{"id":"00000000-0000-0000-0000-000000000007","key":"k"}"#,
            )],
        ),
        (
            "POST",
            "/v1/telemetry/batches".into(),
            vec![Canned::empty(200)],
        ),
        (
            "POST",
            "/v1/telemetry/snapshots".into(),
            vec![Canned::empty(201)],
        ),
    ])
}

/// The batches the hub received, in order.
fn batches(hub: &TestHub) -> Vec<ClientBatch> {
    hub.requests()
        .iter()
        .filter(|r| r.path == "/v1/telemetry/batches")
        .map(|r| serde_json::from_slice(&gunzip_limited(&r.bytes, 1 << 20).unwrap()).unwrap())
        .collect()
}

/// A client of `folder` on `hub`, sending a batch every 2 s, in the world `world`.
fn play(folder: GameFolder, hub: &TestHub, world: &str) -> Harness {
    let mut h = Harness::start(
        folder,
        Options {
            hub: Some(hub.url.clone()),
            ..Options::default()
        },
    );
    h.world_mut().insert_resource(TelemetryConfig {
        batch_every: Duration::from_secs(2),
        limits: send::Limits {
            per_minute: 100,
            ..send::Limits::default()
        },
        ..TelemetryConfig::default()
    });
    h.wait_for(&L::lang("home.singleplayer"), STARTUP);
    h.click(&L::lang("home.singleplayer"));
    h.play_world(world);
    h.wait_for_game_state(GameState::Game, SERVER);
    h
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn on_a_stay_in_a_world_goes_to_the_hub_in_batches() {
    let hub = hub();
    let folder = GameFolder::new()
        .with_world("Wanderwood")
        .with_file("video.ron", "(telemetry: true)");
    let mut h = play(folder, &hub, "Wanderwood");
    // the recorder runs for telemetry alone
    assert!(h.world().contains_resource::<Recorder>());
    h.wait_until("two batches taken", SERVER, |_| batches(&hub).len() >= 2);

    h.press(bevy::input::keyboard::KeyCode::Escape);
    h.click(&L::role(Role::Button, "Save and quit to title"));
    h.wait_for(&L::lang("home.singleplayer"), SERVER);
    h.wait_until("the last batch taken", SERVER, |_| {
        batches(&hub).last().is_some_and(|b| b.ended)
    });

    let batches = batches(&hub);
    let first = &batches[0];
    let header = first
        .header
        .as_ref()
        .expect("the first batch has the header");
    assert_eq!(header.kind, SessionKind::Solo);
    assert!(!header.build.commit.is_empty());
    assert!(header.machine.cores > 0);
    assert!(batches[1..].iter().all(|b| b.header.is_none()));
    assert!(batches.iter().all(|b| b.session == first.session));
    let seqs: Vec<u32> = batches.iter().map(|b| b.seq).collect();
    assert_eq!(seqs, (0..batches.len() as u32).collect::<Vec<_>>());
    assert!(batches.iter().filter(|b| b.ended).count() == 1);
    // seconds of the game, each once
    let times: Vec<f32> = batches
        .iter()
        .flat_map(|b| b.seconds.iter().map(|s| s.t))
        .collect();
    assert!(times.windows(2).all(|w| w[0] < w[1]), "{times:?}");
    assert!(batches
        .iter()
        .flat_map(|b| &b.seconds)
        .any(|s| s.state == "Game" && s.frames > 0));
    assert!(batches.iter().any(|b| !b.minutes.is_empty()));
    let sent = serde_json::to_string(&batches).unwrap();
    assert!(!sent.contains("Wanderwood"), "the world's name is not sent");

    let request = hub
        .requests()
        .into_iter()
        .find(|r| r.path == "/v1/telemetry/batches")
        .unwrap();
    assert_eq!(
        request.header(TELEMETRY_HEADER),
        Some("00000000-0000-0000-0000-000000000007:k")
    );
    assert_eq!(request.header("content-encoding"), Some("gzip"));
    // what the player can read of the last batch sent; no report was written for it
    let folder = h.folder().join(FOLDER);
    assert!(folder.join(send::LAST_BATCH_FILE).exists());
    assert!(!h.folder().join(REPORTS_FOLDER).exists());
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_lag_marked_sends_the_report_of_the_moment_without_the_player_s_folder() {
    let hub = hub();
    let folder = GameFolder::new()
        .with_world("Marked")
        .with_file("video.ron", "(telemetry: true)");
    let mut h = play(folder, &hub, "Marked");
    h.frames(30);
    h.press(bevy::input::keyboard::KeyCode::F9);
    let snapshots = |hub: &TestHub| {
        hub.requests()
            .into_iter()
            .filter(|r| r.path.starts_with("/v1/telemetry/snapshots"))
            .collect::<Vec<_>>()
    };
    h.wait_until("the snapshot taken", SERVER, |_| {
        !snapshots(&hub).is_empty()
    });
    // the mark, or a long frame of this slow build just before it (a minute apart at least)
    let request = snapshots(&hub).remove(0);
    let reason = ["mark", "frame", "stall"]
        .into_iter()
        .find(|r| request.path.contains(&format!("reason={r}")))
        .unwrap_or_else(|| panic!("{}", request.path));
    assert_eq!(request.header("content-encoding"), Some("gzip"));
    let json = String::from_utf8(gunzip_limited(&request.bytes, 64 << 20).unwrap()).unwrap();
    let report: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(report["reason"], reason);
    let game_folder = h.folder().display().to_string();
    assert!(!json.contains(&game_folder), "the game folder is not sent");
    assert!(!json.contains("Marked"), "nor the world's name");
    assert!(h.folder().join(FOLDER).join("snapshots.ron").exists());
    // the batches say when it was taken, in the same session
    h.wait_until("a batch with the snapshot", SERVER, |_| {
        batches(&hub).iter().flat_map(|b| &b.events).any(|e| {
            matches!(&e.kind, rustcraft_protocol::telemetry::EventKind::Snapshot { reason: r } if r == reason)
        })
    });
    let session = batches(&hub)[0].session;
    assert!(
        request.path.contains(&format!("session={session}")),
        "{}",
        request.path
    );
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn off_nothing_goes() {
    let hub = hub();
    let mut h = play(GameFolder::new().with_world("Kept"), &hub, "Kept");
    assert!(!h.world().contains_resource::<Recorder>());
    h.frames(200);
    assert!(hub.requests().is_empty());
    assert!(!h.folder().join(FOLDER).exists());
}

/// What telemetry costs the game: the same flight over new land, the setting off then on, `BENCH_RUNS`
/// times each (2), alternated. Says the frame times of each run, and of the runs with it on the
/// time of telemetry's own work on the main thread (the zone `report.telemetry`), per frame.
/// A batch goes every 10 s, to a stand-in for the hub.
///
/// ```sh
/// cargo test -p client --release e2e::telemetry::bench_telemetry_cost -- --ignored --nocapture \
///     --test-threads 1
/// ```
///
/// `BENCH_RD` is the render distance (8 by default), `BENCH_SECONDS` each flight (30 s).
#[test]
#[ignore = "benchmark: run it in release with --ignored"]
fn bench_telemetry_cost() {
    use crate::world::ClientWorldMap;
    use bevy::input::keyboard::KeyCode;
    use bevy::math::Vec3;
    use shared::players::game_mode::GameMode;
    use std::time::Instant;

    let env = |name: &str, default: f64| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    let render = env("BENCH_RD", 8.) as u32;
    let seconds = env("BENCH_SECONDS", 30.);
    let runs = env("BENCH_RUNS", 2.) as usize;
    let hub = hub();
    for run in 0..runs * 2 {
        let on = run % 2 == 1;
        let folder = GameFolder::new()
            .with_file(
                "video.ron",
                &format!("(render_distance: {render}, telemetry: {on})"),
            )
            .with_seeded_world("Flight", 7, 0, Duration::ZERO)
            .with_player("Flight", "Tester", |player| {
                player.position = Vec3::new(0., 140., 0.);
                player.game_mode = GameMode::Creative;
                player.is_flying = true;
            });
        let mut h = Harness::start(
            folder,
            Options {
                width: 640,
                height: 360,
                hub: Some(hub.url.clone()),
                ..Options::default()
            },
        );
        h.world_mut().insert_resource(TelemetryConfig {
            batch_every: Duration::from_secs(10),
            ..TelemetryConfig::default()
        });
        h.wait_for(&L::lang("home.singleplayer"), STARTUP);
        h.click(&L::lang("home.singleplayer"));
        h.play_world("Flight");
        h.wait_for_game_state(GameState::Game, SERVER);
        // the chunks around the start arrive and are shown
        let start = Instant::now();
        let mut last = (usize::MAX, Instant::now());
        while last.1.elapsed().as_secs_f64() < 3. && start.elapsed().as_secs() < 180 {
            h.frames(1);
            let held = h.world().resource::<ClientWorldMap>().blocks.chunk_count();
            if held != last.0 {
                last = (held, Instant::now());
            }
        }
        let from = h
            .world()
            .get_resource::<Recorder>()
            .map(|r| r.t(Instant::now()));
        h.key_down(KeyCode::ControlLeft);
        h.key_down(KeyCode::KeyW);
        let mut frames = Vec::new();
        let flight = Instant::now();
        while flight.elapsed().as_secs_f64() < seconds {
            let frame = Instant::now();
            h.frames(1);
            frames.push(frame.elapsed().as_secs_f64() * 1e3);
        }
        h.key_up(KeyCode::KeyW);
        h.key_up(KeyCode::ControlLeft);
        let count = frames.len();
        frames.sort_by(f64::total_cmp);
        let at = |q: f64| frames[((count - 1) as f64 * q).round() as usize];
        let mean = frames.iter().sum::<f64>() / count as f64;
        // telemetry's own time on the main thread, as the report's zones measured it
        let zone = h
            .world()
            .get_resource::<Recorder>()
            .zip(from)
            .map(|(r, from)| {
                let id = r.names.list.iter().position(|n| n == "report.telemetry");
                let (mut total, mut calls, mut max) = (0f64, 0u64, 0f64);
                for second in r.seconds.iter().filter(|s| s.t > from) {
                    for &(name, ms, n, longest) in &second.scopes {
                        if Some(name as usize) == id {
                            total += ms as f64;
                            calls += n as u64;
                            max = max.max(longest as f64);
                        }
                    }
                }
                serde_json::json!({
                    "total_ms": total, "calls": calls,
                    "per_call_us": total * 1e3 / calls.max(1) as f64, "max_ms": max,
                })
            });
        let result = serde_json::json!({
            "telemetry": on, "frames": count, "mean": mean, "p50": at(0.5), "p95": at(0.95),
            "p99": at(0.99), "max": at(1.), "zone": zone,
        });
        println!("{result}");
        drop(h);
    }
    let batches = batches(&hub);
    println!(
        "{} batches taken, the largest {} bytes gzipped",
        batches.len(),
        hub.requests()
            .iter()
            .filter(|r| r.path == "/v1/telemetry/batches")
            .map(|r| r.bytes.len())
            .max()
            .unwrap_or(0)
    );
}
