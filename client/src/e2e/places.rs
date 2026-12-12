//! Pictures of the places of a file, for a human to look at: any place of any world, a pack's
//! included, without a test of its own.
//!
//! The file `RUSTCRAFT_PLACES` names gives the seed of the world, the packs of `assets/content/`
//! whose built mods the world runs (none without a `pack` line), a centre, then the places to
//! stand at, each followed by the pictures taken from there:
//!
//! ```text
//! seed 7
//! pack abyss
//! centre 912 -340
//! stand 0 90 0
//! shot 00_mouth 60 150 -210 0 10 0
//! shot 01_rim 145 72 40 110 40 -110
//! stand 0 -150 0
//! shot 02_ledges -40 -125 30 -110 -175 -10
//! ```
//!
//! Positions are from the centre in x and z, absolute in y: `stand x y z`, then `shot name fx fy
//! fz tx ty tz`, the camera at `f` looking at `t`. A line `render 28` shows that many chunks
//! around the player instead of 16, for a place seen from farther away. A line `time 17.5` sets
//! the day's clock, in hours (12 noon, 0 midnight), for the shots after it; they are at noon
//! before any. A stand after it starts its world at that hour, so that the server's clock, by
//! which the mods live, is at it too; a shot after it within a stand sets the sky's clock only.
//! A line `weather rain` (or `thunder`, `clear`) sets the weather the client shows for the
//! shots after it, clear before any. A line `wait 40` runs the game that many seconds before the next shot: the time for a mod's
//! creatures to appear around the player and fly. A line `summon abyss_tortoise x y z` after a
//! stand puts a creature of a pack there, its feet at the point (from the centre, as a stand),
//! once the stand's world is loaded: the pack's mod answers `/abyss_summon` (the Abyss's does). A line
//! `command /gamemode survival` sends that command right before the wait of the next shot (a
//! player in survival is a prey to a pack's creatures). A line `up -1` turns the camera of the
//! shots after it upside down, as a player's where the gravity pulls up (`up 1` back). Blank
//! lines and lines starting with `#` are left out.
//!
//! A line `biomes atlas` makes the world with the biomes of the new worlds (`biomes.ron`) instead
//! of the Classic ones, which the worlds of the files written before it have.
//!
//! A line `vault 400 1500` gives the client the vault of the world, its fade and its void
//! (`docs/rfcs/space-rising.md`), as a pack that declares one would: to look at the Voûte
//! without the pack.
//!
//! The pictures are drawn with the shaders at High, the physical sky and its horizon skirt
//! with them, as in a player's game: the harness's default, Off, draws neither.

use web_time::{Duration, Instant};

use bevy::camera::visibility::RenderLayers;
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use shared::players::game_mode::GameMode;
use shared::players::Player;
use shared::world::{BiomeSet, Vault, WeatherKind};
use shared::{DAY_DURATION_IN_TICKS, MIDNIGHT_IN_DAY, NOON_IN_DAY};

use super::game::enter_world_with;
use super::harness::{Harness, Options};
use super::seed::GameFolder;
use crate::camera::{underwater_fog_system, CameraController};
use crate::constants::SAVE_PATH;
use crate::network::TEST_PACKS_FOLDER;
use crate::portal::TURNED_AWAY_LAYER;
use crate::world::rendering::graphics::ShaderQuality;
use crate::world::time::ClientTime;
use crate::world::weather::ClientWeather;
use crate::world::ClientWorldMap;

/// A picture: its name, where the camera is and where it looks, from the centre, the hour of
/// the day's clock it is taken at, if not noon, the commands sent before it, and the seconds
/// the game runs before it.
struct Shot {
    name: String,
    from: Vec3,
    to: Vec3,
    hour: Option<f32>,
    weather: WeatherKind,
    commands: Vec<String>,
    wait: f32,
    /// The camera's up: +y, or -y where the gravity pulls up (`up -1`).
    up: Vec3,
}

/// One place to stand, the hour its world starts at, if not noon, the creatures summoned there
/// (a name, where their feet go, from the centre), and the pictures taken from there.
struct Stand {
    at: Vec3,
    hour: Option<f32>,
    summons: Vec<(String, Vec3)>,
    shots: Vec<Shot>,
}

/// What a file of places says.
struct Places {
    seed: u32,
    packs: Vec<String>,
    biomes: BiomeSet,
    centre: Vec3,
    /// The render distance, in chunks.
    render: u32,
    /// The vault the client is given, if the file gives one.
    vault: Option<Vault>,
    stands: Vec<Stand>,
}

/// Reads the places of `text`, written as the module says.
fn parse(text: &str) -> Result<Places, String> {
    let (mut seed, mut centre, mut stands) = (None, None, Vec::<Stand>::new());
    let mut packs = Vec::new();
    let mut biomes = BiomeSet::Classic;
    let mut render = 16;
    let mut vault = None;
    let mut hour = None;
    let mut weather = WeatherKind::Clear;
    let mut wait = 0.0;
    let mut commands = Vec::new();
    let mut up = Vec3::Y;
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let numbers = |from: usize, count: usize| -> Result<Vec<f32>, String> {
            let numbers: Vec<f32> = words[from..]
                .iter()
                .map(|word| word.parse::<f32>())
                .collect::<Result<_, _>>()
                .map_err(|err| format!("line {}: {err}", number + 1))?;
            if numbers.len() != count {
                return Err(format!("line {}: {count} numbers wanted", number + 1));
            }
            Ok(numbers)
        };
        match words[0] {
            "seed" => {
                let word = words
                    .get(1)
                    .ok_or(format!("line {}: no seed", number + 1))?;
                seed = Some(
                    word.parse()
                        .map_err(|err| format!("line {}: {err}", number + 1))?,
                );
            }
            "pack" if words.len() == 2 => packs.push(words[1].to_string()),
            "biomes" if words.len() == 2 => {
                biomes = match words[1] {
                    "classic" => BiomeSet::Classic,
                    "atlas" => BiomeSet::Atlas,
                    other => return Err(format!("line {}: what biomes are {other}?", number + 1)),
                };
            }
            "render" if words.len() == 2 => {
                render = words[1]
                    .parse()
                    .map_err(|err| format!("line {}: {err}", number + 1))?;
            }
            "vault" => {
                let at = numbers(1, 2)?;
                vault = Some(
                    Vault::new(at[0] as i32, at[1] as i32)
                        .ok_or(format!("line {}: a void above the fade", number + 1))?,
                );
            }
            "time" => {
                let at = numbers(1, 1)?[0];
                if !(0.0..24.0).contains(&at) {
                    return Err(format!("line {}: an hour from 0 to 24", number + 1));
                }
                hour = Some(at);
            }
            "weather" if words.len() == 2 => {
                weather = match words[1] {
                    "clear" => WeatherKind::Clear,
                    "rain" => WeatherKind::Rain,
                    "thunder" => WeatherKind::Thunder,
                    other => return Err(format!("line {}: what weather is {other}?", number + 1)),
                };
            }
            "wait" => {
                wait = numbers(1, 1)?[0];
                if wait < 0.0 {
                    return Err(format!("line {}: seconds to wait, not less", number + 1));
                }
            }
            "up" => {
                up = if numbers(1, 1)?[0] < 0.0 {
                    Vec3::NEG_Y
                } else {
                    Vec3::Y
                };
            }
            "centre" => {
                let at = numbers(1, 2)?;
                centre = Some(Vec3::new(at[0] + 0.5, 0.0, at[1] + 0.5));
            }
            "stand" => {
                if !commands.is_empty() {
                    return Err(format!(
                        "line {}: a command with no shot after it",
                        number + 1
                    ));
                }
                let at = numbers(1, 3)?;
                stands.push(Stand {
                    at: Vec3::new(at[0], at[1], at[2]),
                    hour,
                    summons: Vec::new(),
                    shots: Vec::new(),
                });
            }
            "command" if words.len() > 1 && words[1].starts_with('/') => {
                if stands.is_empty() {
                    return Err(format!("line {}: a command before any stand", number + 1));
                }
                commands.push(words[1..].join(" "));
            }
            "summon" if words.len() > 1 => {
                let at = numbers(2, 3)?;
                let stand = stands
                    .last_mut()
                    .ok_or(format!("line {}: a summon before any stand", number + 1))?;
                stand
                    .summons
                    .push((words[1].to_string(), Vec3::new(at[0], at[1], at[2])));
            }
            "shot" if words.len() > 1 => {
                let at = numbers(2, 6)?;
                let stand = stands
                    .last_mut()
                    .ok_or(format!("line {}: a shot before any stand", number + 1))?;
                stand.shots.push(Shot {
                    name: words[1].to_string(),
                    from: Vec3::new(at[0], at[1], at[2]),
                    to: Vec3::new(at[3], at[4], at[5]),
                    hour,
                    weather,
                    commands: std::mem::take(&mut commands),
                    wait,
                    up,
                });
                wait = 0.0;
            }
            other => return Err(format!("line {}: what is {other}?", number + 1)),
        }
    }
    if !commands.is_empty() {
        return Err("a command with no shot after it".to_string());
    }
    Ok(Places {
        seed: seed.ok_or("no seed")?,
        packs,
        biomes,
        centre: centre.ok_or("no centre")?,
        render,
        vault,
        stands,
    })
}

/// Saved with `UI_SNAPSHOTS=1`.
#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 RUSTCRAFT_PLACES=<file> cargo test --release -p client e2e::places -- --ignored"]
fn snapshot_the_places_of_a_file() {
    let file = std::env::var("RUSTCRAFT_PLACES").expect("RUSTCRAFT_PLACES names a file");
    let text = std::fs::read_to_string(&file).unwrap_or_else(|err| panic!("{file}: {err}"));
    let places = parse(&text).unwrap_or_else(|err| panic!("{file}: {err}"));
    let from_centre = |at: Vec3| places.centre + at;
    for (i, stand) in places.stands.iter().enumerate() {
        let mut h = enter_at(
            &format!("Places{i}"),
            places.seed,
            &places.packs,
            places.biomes,
            places.render,
            from_centre(stand.at),
            stand.hour,
        );
        for (name, at) in &stand.summons {
            let at = from_centre(*at);
            h.command(&format!("/abyss_summon {name} {} {} {}", at.x, at.y, at.z));
        }
        if let Some(vault) = places.vault {
            h.world_mut()
                .resource_mut::<ClientWorldMap>()
                .blocks
                .set_vault(Some(vault));
        }
        // the chunks that came last are meshed, and lit, a while after
        settle_frames(&mut h, 20.);
        for (shot, hour) in stand.shots.iter().zip(hours_to_set(stand)) {
            for command in &shot.commands {
                h.command(command);
            }
            settle_frames(&mut h, shot.wait.into());
            if let Some(hour) = hour {
                set_hour(&mut h, hour);
            }
            set_weather(&mut h, shot.weather);
            shoot(
                &mut h,
                &shot.name,
                from_centre(shot.from),
                from_centre(shot.to),
                shot.up,
            );
        }
    }
}

/// Panoramas of the main menu from the shots of the file `RUSTCRAFT_PLACES` names, one from
/// each shot's camera (`e2e::panorama`), its target where the view starts: the six blurred faces
/// in `target/ui-snapshots/panoramas/<shot>/`, the sharp ones in its `sharp/`, and in `view.txt`
/// the yaw and the pitch of the menu's camera toward the target. To choose a panorama.
#[test]
#[ignore = "pictures for a human: BENCH_GPU=1 RUSTCRAFT_PLACES=<file> cargo test --release -p client e2e::places::take_panoramas -- --ignored"]
fn take_panoramas_at_the_places_of_a_file() {
    let file = std::env::var("RUSTCRAFT_PLACES").expect("RUSTCRAFT_PLACES names a file");
    let text = std::fs::read_to_string(&file).unwrap_or_else(|err| panic!("{file}: {err}"));
    let places = parse(&text).unwrap_or_else(|err| panic!("{file}: {err}"));
    let from_centre = |at: Vec3| places.centre + at;
    let out =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/ui-snapshots/panoramas");
    for (i, stand) in places.stands.iter().enumerate() {
        let mut h = enter_at(
            &format!("Panoramas{i}"),
            places.seed,
            &places.packs,
            places.biomes,
            places.render,
            from_centre(stand.at),
            stand.hour,
        );
        let side = super::panorama::CAPTURED;
        h.resize(side, side);
        settle_frames(&mut h, 20.);
        for (shot, hour) in stand.shots.iter().zip(hours_to_set(stand)) {
            settle_frames(&mut h, shot.wait.into());
            if let Some(hour) = hour {
                set_hour(&mut h, hour);
            }
            set_weather(&mut h, shot.weather);
            let world = h.world_mut();
            let camera = world
                .query_filtered::<Entity, With<Camera3d>>()
                .iter(world)
                .next()
                .unwrap();
            let folder = out.join(&shot.name);
            super::panorama::take_the_faces(
                &mut h,
                camera,
                from_centre(shot.from),
                &folder,
                &folder.join("sharp"),
            );
            let to = shot.to - shot.from;
            let yaw = (-to.x).atan2(-to.z);
            let pitch = to.y.atan2(to.xz().length());
            std::fs::write(folder.join("view.txt"), format!("{yaw} {pitch}\n")).unwrap();
        }
    }
}

/// What the passes cost the GPU at each shot of the file `RUSTCRAFT_PLACES` names, at 1920 by
/// 1080, on the GPU (`BENCH_GPU=1`): the mean over 120 frames of the pass of the seas of the
/// veils (`veil_render.rs`), of their shade map, of the opaque pass and of the whole frame,
/// printed.
#[test]
#[ignore = "benchmark: BENCH_GPU=1 RUSTCRAFT_PLACES=<file> cargo test --release -p client e2e::places::bench -- --ignored --nocapture"]
fn bench_the_passes_at_the_places_of_a_file() {
    // SAFETY: a benchmark runs alone
    unsafe { std::env::set_var("RUSTCRAFT_GPU_TIMINGS", "1") };
    // Each frame waits for the GPU, which reads back the times of the passes too
    unsafe { std::env::set_var("BENCH_GPU_TIMES", "1") };
    let file = std::env::var("RUSTCRAFT_PLACES").expect("RUSTCRAFT_PLACES names a file");
    let text = std::fs::read_to_string(&file).unwrap_or_else(|err| panic!("{file}: {err}"));
    let places = parse(&text).unwrap_or_else(|err| panic!("{file}: {err}"));
    let frames_ms = &crate::world::rendering::bench::GPU_FRAMES_MS;
    let from_centre = |at: Vec3| places.centre + at;
    for (i, stand) in places.stands.iter().enumerate() {
        let mut h = enter_at(
            &format!("Bench{i}"),
            places.seed,
            &places.packs,
            places.biomes,
            places.render,
            from_centre(stand.at),
            stand.hour,
        );
        h.resize(1920, 1080);
        settle_frames(&mut h, 20.);
        for (shot, hour) in stand.shots.iter().zip(hours_to_set(stand)) {
            if let Some(hour) = hour {
                set_hour(&mut h, hour);
            }
            set_weather(&mut h, shot.weather);
            shoot(
                &mut h,
                &shot.name,
                from_centre(shot.from),
                from_centre(shot.to),
                shot.up,
            );
            // The cameras draw only into an image: drawing into the window, which has no
            // surface, they draw nothing
            h.set_camera_targets(bevy::camera::RenderTarget::Image(h.target.clone().into()));
            h.frames(30);
            frames_ms.lock().unwrap().clear();
            let mut sums = std::collections::BTreeMap::<String, (f64, u32)>::new();
            for _ in 0..120 {
                h.frames(1);
                let store = h.world().resource::<bevy::diagnostic::DiagnosticsStore>();
                for diagnostic in store.iter() {
                    let path = diagnostic.path().as_str();
                    if let (Some(pass), Some(value)) =
                        (path.strip_suffix("/elapsed_gpu"), diagnostic.value())
                    {
                        let entry = sums.entry(pass.to_string()).or_default();
                        entry.0 += value;
                        entry.1 += 1;
                    }
                }
            }
            let mean = |pass: &str| {
                sums.get(pass)
                    .map_or(f64::NAN, |(sum, n)| sum / f64::from(*n))
            };
            h.set_camera_targets(bevy::camera::RenderTarget::Window(
                bevy::window::WindowRef::Primary,
            ));
            let mut frames = frames_ms.lock().unwrap().clone();
            frames.sort_by(f64::total_cmp);
            println!(
                "{}: veil {:.2} ms, shade map {:.2} ms, opaque {:.2} ms, frame {:.2} ms on the \
                 GPU (median)",
                shot.name,
                mean("render/veil"),
                mean("render/veil_shade"),
                mean("render/main_opaque_pass_3d"),
                frames.get(frames.len() / 2).copied().unwrap_or(f64::NAN),
            );
        }
    }
}

/// For each shot of `stand`, the hour to set the sky's clock at before it, if it is not at it
/// already: the clock is the one the last `time` line set, or the stand's start.
fn hours_to_set(stand: &Stand) -> Vec<Option<f32>> {
    let mut sky = stand.hour;
    stand
        .shots
        .iter()
        .map(|shot| {
            let changed = shot.hour != sky;
            sky = shot.hour;
            shot.hour.filter(|_| changed)
        })
        .collect()
}

#[test]
fn a_file_of_places_is_read_from_the_centre() {
    let places = parse(
        "seed 7\n# the mouth\npack abyss\ncentre 10 -20\n\nstand 0 90 0\nshot a 1 2 3 4 5 6\n\
         stand 0 -150 0\n",
    )
    .unwrap();
    assert_eq!(places.seed, 7);
    assert_eq!(places.packs, ["abyss"]);
    assert_eq!(places.render, 16);
    assert_eq!(places.centre, Vec3::new(10.5, 0.0, -19.5));
    assert_eq!(places.stands.len(), 2);
    let shot = &places.stands[0].shots[0];
    assert_eq!(
        (shot.name.as_str(), shot.from, shot.to, shot.hour, shot.wait),
        ("a", Vec3::new(1., 2., 3.), Vec3::new(4., 5., 6.), None, 0.)
    );
    assert!(places.stands[1].shots.is_empty());
    assert!(parse("seed 7\ncentre 0 0\nshot a 1 2 3 4 5 6").is_err());
    assert!(parse("centre 0 0").is_err());
    let far = parse("seed 7\ncentre 0 0\nrender 28\n").unwrap();
    assert_eq!(far.render, 28);
    // the camera's up holds for the shots after it: -y where the gravity pulls up
    let turned = parse(
        "seed 7\ncentre 0 0\nstand 0 0 0\nshot a 0 0 0 1 1 1\nup -1\nshot b 0 0 0 1 1 1\n\
         up 1\nshot c 0 0 0 1 1 1\n",
    )
    .unwrap();
    let ups: Vec<Vec3> = turned.stands[0].shots.iter().map(|shot| shot.up).collect();
    assert_eq!(ups, [Vec3::Y, Vec3::NEG_Y, Vec3::Y]);
    // the hour holds for the shots after it, from stand to stand
    let hours = parse(
        "seed 7\ncentre 0 0\nstand 0 0 0\nshot a 0 0 0 1 1 1\ntime 17.5\nshot b 0 0 0 1 1 1\n\
         stand 0 0 0\nshot c 0 0 0 1 1 1\ntime 7\nshot d 0 0 0 1 1 1\n",
    )
    .unwrap();
    let of = |stand: usize, shot: usize| hours.stands[stand].shots[shot].hour;
    assert_eq!(
        [of(0, 0), of(0, 1), of(1, 0), of(1, 1)],
        [None, Some(17.5), Some(17.5), Some(7.)]
    );
    assert!(parse("seed 7\ncentre 0 0\ntime 24\n").is_err());
    // the weather holds for the shots after it, clear before any
    let weathers = parse(
        "seed 7\ncentre 0 0\nstand 0 0 0\nshot a 0 0 0 1 1 1\nweather rain\n\
         shot b 0 0 0 1 1 1\n",
    )
    .unwrap();
    let kinds: Vec<_> = weathers.stands[0].shots.iter().map(|s| s.weather).collect();
    assert_eq!(kinds, [WeatherKind::Clear, WeatherKind::Rain]);
    assert!(parse("seed 7\ncentre 0 0\nweather hail\n").is_err());
    // a stand starts its world at the hour then
    let starts = |stand: usize| hours.stands[stand].hour;
    assert_eq!([starts(0), starts(1)], [None, Some(17.5)]);
    // the sky's clock is set when the hour is not the one last set, back to the stand's too
    let back = parse(
        "seed 7\ncentre 0 0\ntime 17.5\nstand 0 0 0\nshot a 0 0 0 1 1 1\ntime 7\n\
         shot b 0 0 0 1 1 1\nshot c 0 0 0 1 1 1\ntime 17.5\nshot d 0 0 0 1 1 1\n",
    )
    .unwrap();
    assert_eq!(
        hours_to_set(&back.stands[0]),
        [None, Some(7.), None, Some(17.5)]
    );
    // a wait is for the next shot only
    let waits = parse(
        "seed 7\ncentre 0 0\nstand 0 0 0\nwait 40\nshot a 0 0 0 1 1 1\nshot b 0 0 0 1 1 1\n\
         wait 2.5\nshot c 0 0 0 1 1 1\n",
    )
    .unwrap();
    let shots = &waits.stands[0].shots;
    assert_eq!(
        [shots[0].wait, shots[1].wait, shots[2].wait],
        [40., 0., 2.5]
    );
    assert!(parse("seed 7\ncentre 0 0\nwait -1\n").is_err());
    assert!(parse("seed 7\ncentre 0 0\nwait\n").is_err());
    // a summon is the last stand's, from the centre too
    let summons = parse("seed 7\ncentre 0 0\nstand 0 0 0\nsummon abyss_weaver 1 -2 3.5\n").unwrap();
    assert_eq!(
        summons.stands[0].summons,
        [("abyss_weaver".to_string(), Vec3::new(1., -2., 3.5))]
    );
    assert!(parse("seed 7\ncentre 0 0\nsummon abyss_weaver 1 2 3\n").is_err());
    assert!(parse("seed 7\ncentre 0 0\nstand 0 0 0\nsummon abyss_weaver 1 2\n").is_err());
    // a command is the next shot's, sent as it is written
    let commands = parse(
        "seed 7\ncentre 0 0\nstand 0 0 0\nshot a 0 0 0 1 1 1\ncommand /gamemode survival\n\
         shot b 0 0 0 1 1 1\n",
    )
    .unwrap();
    let shots = &commands.stands[0].shots;
    assert!(shots[0].commands.is_empty());
    assert_eq!(shots[1].commands, ["/gamemode survival"]);
    assert!(parse("seed 7\ncentre 0 0\ncommand /gamemode survival\n").is_err());
    assert!(parse("seed 7\ncentre 0 0\nstand 0 0 0\ncommand gamemode\n").is_err());
    assert!(parse("seed 7\ncentre 0 0\nstand 0 0 0\ncommand /gamemode survival\n").is_err());
}

/// The tick of the day's clock at `hour` (12 noon, 0 midnight) of the day the clock is in.
fn tick_at(hour: f32, now: u64) -> u64 {
    let day = now - now % DAY_DURATION_IN_TICKS;
    let after_midnight = (hour / 24. * DAY_DURATION_IN_TICKS as f32) as u64;
    day + (MIDNIGHT_IN_DAY + after_midnight) % DAY_DURATION_IN_TICKS
}

#[test]
fn the_hours_of_the_clock_are_those_of_the_day() {
    let now = 10 * DAY_DURATION_IN_TICKS + 123;
    assert_eq!(tick_at(12., now), 10 * DAY_DURATION_IN_TICKS + NOON_IN_DAY);
    assert_eq!(
        tick_at(0., now),
        10 * DAY_DURATION_IN_TICKS + MIDNIGHT_IN_DAY
    );
    // the sun is highest at noon, low but up in the morning and the evening, down at night
    use crate::world::celestial::sun_height;
    let sun = |hour: f32| sun_height(tick_at(hour, now));
    assert!(sun(12.) > sun(7.) && sun(12.) > sun(17.5));
    assert!(sun(7.) > 0. && sun(17.5) > 0.);
    assert!(sun(22.) < 0.);
}

/// Sets the day's clock at `hour`, and lets the sky and the clouds take it.
/// Shows the weather `kind` on the client, its levels reached, if it does not already.
fn set_weather(h: &mut Harness, kind: WeatherKind) {
    if h.world().resource::<ClientWeather>().kind != kind {
        h.world_mut().insert_resource(ClientWeather::settled(kind));
        h.frames(10);
    }
}

pub(super) fn set_hour(h: &mut Harness, hour: f32) {
    let tick = tick_at(hour, h.world().resource::<ClientTime>().0);
    h.world_mut().insert_resource(ClientTime(tick));
    h.frames(10);
}

/// A client in a new world of `seed`, deep and with dungeons, at `hour` (noon if `None`),
/// running the built mods of `packs`, showing `render` chunks around, its player flying in
/// creative at `stand`, once the chunks around it are loaded.
pub(super) fn enter_at(
    name: &str,
    seed: u32,
    packs: &[String],
    biomes: BiomeSet,
    render: u32,
    stand: Vec3,
    hour: Option<f32>,
) -> Harness {
    let mut h = enter_as(name, seed, packs, biomes, render, hour, move |player| {
        player.position = stand;
        player.game_mode = GameMode::Creative;
        player.is_flying = true;
    });
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<CameraController>>()
        .single(world)
        .unwrap();
    world.entity_mut(camera).remove::<CameraController>();
    settle(&mut h);
    h
}

/// A client in a new world as `enter_at` makes it, its player saved as `edit` changes it, in the
/// game as soon as it shows: its camera still the player's, the chunks perhaps still loading.
pub(super) fn enter_as(
    name: &str,
    seed: u32,
    packs: &[String],
    biomes: BiomeSet,
    render: u32,
    hour: Option<f32>,
    edit: impl FnOnce(&mut Player),
) -> Harness {
    enter_as_with(name, seed, packs, biomes, render, hour, &[], edit)
}

/// As `enter_as`, the game folder also holding `files`, each a name and its text (the
/// `interface.ron` of a game in French).
#[allow(clippy::too_many_arguments)]
pub(super) fn enter_as_with(
    name: &str,
    seed: u32,
    packs: &[String],
    biomes: BiomeSet,
    render: u32,
    hour: Option<f32>,
    files: &[(&str, &str)],
    edit: impl FnOnce(&mut Player),
) -> Harness {
    let noon = 10 * DAY_DURATION_IN_TICKS + NOON_IN_DAY;
    let start = hour.map_or(noon, |hour| tick_at(hour, noon));
    let mut folder = GameFolder::new();
    copy_mods(packs, &folder.path().join(TEST_PACKS_FOLDER));
    for (file, text) in files {
        folder = folder.with_file(file, text);
    }
    let folder = folder
        .with_file("video.ron", &format!("(render_distance: {render})"))
        .with_seeded_world(name, seed, start, Duration::ZERO)
        .with_player(name, "Tester", edit);
    // clear for good: a long load must not end the clear spell and darken the shots with rain
    let meta = format!(
        "(format_version: 5, name: {name:?}, seed: ({seed}), time: {start}, mobs: {{}}, \
         weather: Some((kind: Clear, ticks_left: 4000000000)), \
         generation: (preset: Default, villages: true, dungeons: true, deep: true, \
         biomes: {biomes:?}))"
    );
    let world = folder.path().join(SAVE_PATH).join(name);
    std::fs::write(world.join("world.ron"), meta).unwrap();
    // with the physical sky, the water and the shading of a player's game
    let options = Options {
        shaders: Some(ShaderQuality::High),
        ..Options::default()
    };
    enter_world_with(folder, name, options)
}

/// Copies the built `.wasm` of each pack of `packs` (`assets/content/<pack>/`) into `content`, the
/// folder of packs of the solo server of a test: its mods run, and the content stays the game's.
/// Each pack is checked first (`server::mods::testing::assert_built`): a stale `.wasm`, built for
/// another mod API, gave pictures without the pack and no failure.
pub(super) fn copy_mods(packs: &[String], content: &std::path::Path) {
    let source = shared::paths::source_assets().join("content");
    for pack in packs {
        server::mods::testing::assert_built(source.join(pack));
        let to = content.join(pack);
        std::fs::create_dir_all(&to).expect("a folder for the pack");
        for file in ["gameplay.wasm", "worldgen.wasm"] {
            let from = source.join(pack).join(file);
            if from.is_file() {
                std::fs::copy(&from, to.join(file)).expect("a copied mod");
            }
        }
    }
}

/// Runs frames until no chunk has come for 3 s.
pub(super) fn settle(h: &mut Harness) {
    let mut last = (usize::MAX, Instant::now());
    while last.1.elapsed().as_secs_f64() < 3. {
        h.frames(1);
        let held = h
            .world()
            .resource::<ClientWorldMap>()
            .blocks
            .chunk_positions()
            .count();
        if held != last.0 {
            last = (held, Instant::now());
        }
    }
}

/// Runs frames for `seconds`.
pub(super) fn settle_frames(h: &mut Harness, seconds: f64) {
    let start = Instant::now();
    while start.elapsed().as_secs_f64() < seconds {
        h.frames(1);
    }
}

/// Saves the picture `name` from `from`, looking at `to`, `up` the camera's up.
pub(super) fn shoot(h: &mut Harness, name: &str, from: Vec3, to: Vec3, up: Vec3) {
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<Camera3d>>()
        .iter(world)
        .next()
        .unwrap();
    *world.get_mut::<Transform>(camera).unwrap() =
        Transform::from_translation(from).looking_at(to, up);
    // the fog of the water the camera is in, found for the camera of the player only
    world.entity_mut(camera).insert(CameraController::default());
    world.run_system_once(underwater_fog_system).unwrap();
    world.entity_mut(camera).remove::<CameraController>();
    // The faces the player's eye sees from behind are left out of its view by group
    // (`meshing::turned_away`), the eye taken where the player stands without a camera
    // controller: a shot far from the stand saw through the faces turned to it, stripes of sky
    // through a wall. It draws them all.
    let layers = world
        .get::<RenderLayers>(camera)
        .cloned()
        .unwrap_or_default()
        .with(TURNED_AWAY_LAYER);
    world.entity_mut(camera).insert(layers);
    h.frames(10);
    h.snapshot(name);
}
