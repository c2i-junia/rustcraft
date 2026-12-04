//! Performance telemetry: what a game (with "Send performance data" on) and a server of the hub
//! send to the hub each minute, as JSON compressed with gzip. A session is one stay in a world,
//! from loading it to leaving it; its batches are numbered from 0 and the first carries its
//! header. `t` is in seconds since the session began, times in milliseconds.

use std::collections::BTreeMap;
use std::io::{Read, Write};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Grows when a field changes meaning or goes; a new optional field leaves it.
pub const TELEMETRY_SCHEMA: u32 = 1;

/// The header of an installation's requests: `<installation id>:<key>`.
pub const TELEMETRY_HEADER: &str = "x-rustcraft-telemetry";

/// What the hub answers to a new installation.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Registered {
    pub id: Uuid,
    pub key: String,
}

/// The build that measured: its version, commit, whether its tree had changes, and its cargo
/// profile (`release`, `play`, `debug`…).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Build {
    pub version: String,
    pub commit: String,
    pub dirty: bool,
    pub profile: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Display {
    pub width: u32,
    pub height: u32,
    pub refresh_hz: Option<f32>,
    pub scale: f32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Machine {
    pub os: String,
    pub cpu: String,
    pub cores: u32,
    pub ram_mib: u32,
    pub gpu: String,
    pub driver: String,
    pub backend: String,
    pub display: Option<Display>,
}

/// Where the world of a session runs.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SessionKind {
    /// A solo world, on the integrated server.
    Solo,
    /// A realm of the official network (lobby, games).
    Official,
    /// A hosted world of the hub.
    Realm,
    /// A friend's world opened through the hub's relay.
    Friend,
    /// A server joined by its address.
    Direct,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionHeader {
    pub build: Build,
    pub machine: Machine,
    pub kind: SessionKind,
    /// The realm joined through the hub, which pairs the session with its server's.
    pub realm: Option<Uuid>,
    /// The game of the official network, when it is one.
    pub game: Option<String>,
    /// The port of the server joined, for one of the official network, whose realm the game
    /// does not know: the hub finds the realm by it (`--realm-base-port`, two ports a slot).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// The graphics and game settings that bear on performance, by name.
    pub settings: BTreeMap<String, String>,
}

/// The integrated server of a solo world during a second.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct ServerSample {
    pub ticks: u32,
    pub tick_p50: f32,
    pub tick_max: f32,
    pub busy: f32,
    pub slow_ticks: u32,
    pub chunks_loaded: u32,
    pub generation_queue: u32,
    pub generated_s: f32,
    pub read_s: f32,
    pub sent_chunks_s: f32,
    pub mobs: u32,
    pub players: u32,
    pub sent_kib_s: f32,
}

/// A second of the game, at its end.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct SecondSample {
    pub t: f32,
    pub frames: u32,
    pub frame_p50: f32,
    pub frame_p95: f32,
    pub frame_p99: f32,
    pub frame_max: f32,
    pub main_p50: f32,
    pub main_p95: f32,
    /// The steps of the main schedule: first, fixed, update, post, last (means).
    pub phases: [f32; 5],
    /// Outside it: wait render, extract, other (means).
    pub outside: [f32; 3],
    pub render: Option<f32>,
    pub gpu: Option<f32>,
    pub hitches: u32,
    pub chunks: u32,
    pub backlog: u32,
    pub entities: u32,
    pub visible_meshes: u32,
    pub visible_triangles: u64,
    pub rss_mib: f32,
    pub cpu_busy: f32,
    pub cpu_game: f32,
    pub render_distance: u32,
    pub state: String,
    pub ui: String,
    pub position: Option<[f32; 3]>,
    pub speed: f32,
    pub flying: bool,
    pub rtt_ms: Option<f32>,
    pub loss: Option<f32>,
    pub server: Option<ServerSample>,
}

/// The time of a system, zone, pass or kind of work over a span: total, runs and longest run.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Measure {
    pub name: String,
    /// Where it runs (a schedule, the render thread…), when known.
    pub place: Option<String>,
    pub total_ms: f32,
    pub runs: u32,
    pub max_ms: f32,
}

/// A minute of the game: the times of everything timed in it. `t` is its start.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct MinuteSample {
    pub t: f32,
    pub systems: Vec<Measure>,
    pub zones: Vec<Measure>,
    pub passes: Vec<Measure>,
    /// The messages received from the server, by kind.
    pub messages: Vec<(String, u32)>,
}

/// What made a hitch, by the rule of the report viewer: the render when waiting for it and the
/// extract took longer than the main schedule; else a timed zone of main that took at least a
/// quarter of the frame; else its longest system that is not a mere wrapper.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case", tag = "by", content = "name")]
pub enum Culprit {
    Render,
    Zone(String),
    System(String),
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum EventKind {
    /// A frame much longer than those around it.
    Hitch {
        frame_ms: f32,
        main_ms: f32,
        render_ms: f32,
        culprit: Culprit,
        /// What took the most of it, longest first.
        top: Vec<(String, f32)>,
    },
    /// The player pressed the key that marks a lag.
    Mark,
    State {
        to: String,
    },
    Setting {
        change: String,
    },
    Window {
        change: String,
    },
    /// A warning or an error of the log.
    Log {
        level: String,
        target: String,
        message: String,
    },
    Panic {
        message: String,
        location: Option<String>,
    },
    /// A full report was sent for this moment.
    Snapshot {
        reason: String,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct EventSample {
    pub t: f32,
    #[serde(flatten)]
    pub kind: EventKind,
}

/// What a game sends each minute.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ClientBatch {
    pub schema: u32,
    pub session: Uuid,
    pub seq: u32,
    /// When the session began, in ms since the Unix epoch.
    pub started_at_ms: i64,
    /// In the first batch of the session.
    pub header: Option<SessionHeader>,
    pub seconds: Vec<SecondSample>,
    pub minutes: Vec<MinuteSample>,
    pub events: Vec<EventSample>,
    /// The last batch of the session: the player left the world.
    pub ended: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ServerHeader {
    pub build: Build,
    pub game: Option<String>,
    pub os: String,
    pub cpu: String,
    pub cores: u32,
    pub ram_mib: u32,
}

/// A second of a server of the hub.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct ServerSecondSample {
    pub t: f32,
    pub ticks: u32,
    pub tick_p50: f32,
    pub tick_p95: f32,
    pub tick_max: f32,
    pub busy: f32,
    pub slow_ticks: u32,
    pub players: u32,
    pub mobs: u32,
    pub chunks_loaded: u32,
    pub generation_queue: u32,
    pub generated_s: f32,
    pub read_s: f32,
    pub sent_kib_s: f32,
}

/// A tick over its budget, and the work in it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SlowTickSample {
    pub t: f32,
    pub ms: f32,
    pub work: Vec<(String, f32)>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct ServerMinuteSample {
    pub t: f32,
    pub work: Vec<Measure>,
    /// The time of each hook of each mod (`<mod>.<hook>`).
    pub mods: Vec<Measure>,
    pub slow_ticks: Vec<SlowTickSample>,
}

/// What a server of the hub sends each minute, with its realm's token. A session is one run of
/// the server.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ServerBatch {
    pub schema: u32,
    pub session: Uuid,
    pub seq: u32,
    pub started_at_ms: i64,
    pub header: Option<ServerHeader>,
    pub seconds: Vec<ServerSecondSample>,
    pub minutes: Vec<ServerMinuteSample>,
    pub ended: bool,
}

/// `bytes` compressed with gzip.
pub fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder
        .write_all(bytes)
        .expect("writing to a Vec cannot fail");
    encoder.finish().expect("writing to a Vec cannot fail")
}

/// Decompressed more than the limit allows.
#[derive(Debug, PartialEq, Eq)]
pub enum Gunzip {
    TooLarge,
    Invalid,
}

/// `bytes` decompressed from gzip, refused once they would pass `limit` bytes.
pub fn gunzip_limited(bytes: &[u8], limit: usize) -> Result<Vec<u8>, Gunzip> {
    let mut out = Vec::new();
    let read = flate2::read::GzDecoder::new(bytes)
        .take(limit as u64 + 1)
        .read_to_end(&mut out);
    match read {
        Err(_) => Err(Gunzip::Invalid),
        Ok(_) if out.len() > limit => Err(Gunzip::TooLarge),
        Ok(_) => Ok(out),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn batch() -> ClientBatch {
        let kinds = vec![
            EventKind::Hitch {
                frame_ms: 80.,
                main_ms: 70.,
                render_ms: 9.,
                culprit: Culprit::System("portal_image".into()),
                top: vec![("portal_image".into(), 60.)],
            },
            EventKind::Mark,
            EventKind::State {
                to: "InGame".into(),
            },
            EventKind::Setting {
                change: "render_distance: 16 -> 32".into(),
            },
            EventKind::Window {
                change: "focus lost".into(),
            },
            EventKind::Log {
                level: "WARN".into(),
                target: "client::network".into(),
                message: "slow".into(),
            },
            EventKind::Panic {
                message: "boom".into(),
                location: Some("client/src/main.rs:1".into()),
            },
            EventKind::Snapshot {
                reason: "mark".into(),
            },
        ];
        ClientBatch {
            schema: TELEMETRY_SCHEMA,
            session: Uuid::new_v4(),
            seq: 0,
            started_at_ms: 1_764_790_000_000,
            header: Some(SessionHeader {
                build: Build {
                    version: "1.0.0".into(),
                    commit: "556d3a91".into(),
                    dirty: false,
                    profile: "release".into(),
                },
                machine: Machine {
                    os: "Arch Linux".into(),
                    cpu: "Ryzen".into(),
                    cores: 32,
                    ram_mib: 64_000,
                    gpu: "RTX".into(),
                    driver: "570".into(),
                    backend: "Vulkan".into(),
                    display: Some(Display {
                        width: 2560,
                        height: 1440,
                        refresh_hz: Some(144.),
                        scale: 1.,
                    }),
                },
                kind: SessionKind::Solo,
                realm: None,
                game: None,
                port: None,
                settings: BTreeMap::from([("render_distance".into(), "32".into())]),
            }),
            seconds: vec![SecondSample {
                t: 1.,
                server: Some(ServerSample::default()),
                ..Default::default()
            }],
            minutes: vec![MinuteSample {
                t: 0.,
                systems: vec![Measure {
                    name: "render_system".into(),
                    place: Some("render".into()),
                    total_ms: 300.,
                    runs: 60,
                    max_ms: 9.,
                }],
                ..Default::default()
            }],
            events: kinds
                .into_iter()
                .enumerate()
                .map(|(i, kind)| EventSample { t: i as f32, kind })
                .collect(),
            ended: false,
        }
    }

    #[test]
    fn a_batch_with_every_kind_of_event_goes_through_json() {
        let batch = batch();
        let json = serde_json::to_string(&batch).unwrap();
        assert_eq!(serde_json::from_str::<ClientBatch>(&json).unwrap(), batch);
    }

    #[test]
    fn an_event_is_flat_in_json() {
        let mark = EventSample {
            t: 1.,
            kind: EventKind::Mark,
        };
        assert_eq!(
            serde_json::to_string(&mark).unwrap(),
            r#"{"t":1.0,"kind":"mark"}"#
        );
        let hitch = serde_json::to_value(EventSample {
            t: 2.,
            kind: EventKind::Hitch {
                frame_ms: 50.,
                main_ms: 40.,
                render_ms: 5.,
                culprit: Culprit::Zone("client.meshing".into()),
                top: vec![],
            },
        })
        .unwrap();
        assert_eq!(hitch["kind"], "hitch");
        assert_eq!(hitch["culprit"]["by"], "zone");
        assert_eq!(hitch["culprit"]["name"], "client.meshing");
    }

    #[test]
    fn a_server_batch_goes_through_json() {
        let batch = ServerBatch {
            schema: TELEMETRY_SCHEMA,
            session: Uuid::new_v4(),
            seq: 3,
            started_at_ms: 1,
            header: None,
            seconds: vec![ServerSecondSample::default()],
            minutes: vec![ServerMinuteSample {
                slow_ticks: vec![SlowTickSample {
                    t: 4.,
                    ms: 68.,
                    work: vec![("collect_ready".into(), 60.)],
                }],
                ..Default::default()
            }],
            ended: true,
        };
        let json = serde_json::to_string(&batch).unwrap();
        assert_eq!(serde_json::from_str::<ServerBatch>(&json).unwrap(), batch);
    }

    #[test]
    fn gzip_round_trips_and_refuses_what_grows_too_large() {
        let small = vec![7u8; 1024];
        assert_eq!(gunzip_limited(&gzip(&small), 512 * 1024).unwrap(), small);
        let big = vec![0u8; 600_000];
        assert_eq!(
            gunzip_limited(&gzip(&big), 512 * 1024),
            Err(Gunzip::TooLarge)
        );
        assert_eq!(
            gunzip_limited(b"not gzip", 512 * 1024),
            Err(Gunzip::Invalid)
        );
    }
}
